//! 按目标 URL 读取 Cookie 库（压测引擎预留 Cookie 快照）。

use rusqlite::{params, Connection};

use astroman_proto::util::now_ms;

fn host_matches(host: &str, domain: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    if cookie_path == "/" || request_path == cookie_path {
        return true;
    }
    request_path.starts_with(cookie_path)
}

/// 为一次请求挑选需要携带的 Cookie，返回 `name=value` 列表
pub fn cookies_for_url(conn: &Connection, url: &reqwest::Url) -> Vec<String> {
    let Some(host) = url.host_str() else {
        return Vec::new();
    };
    let request_path = url.path();
    let secure_request = url.scheme() == "https";
    let now = now_ms();

    let mut stmt =
        match conn.prepare("SELECT domain, path, name, value, secure, expires_at FROM cookies") {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4).unwrap_or(0) != 0,
            row.get::<_, Option<i64>>(5)?,
        ))
    });

    let mut cookies = Vec::new();
    let mut expired = Vec::new();
    if let Ok(rows) = rows {
        for row in rows.flatten() {
            let (domain, path, name, value, secure, expires_at) = row;
            if let Some(at) = expires_at {
                if at <= now {
                    expired.push((domain.clone(), path.clone(), name.clone()));
                    continue;
                }
            }
            if !host_matches(host, &domain) {
                continue;
            }
            if !path_matches(request_path, &path) {
                continue;
            }
            if secure && !secure_request {
                continue;
            }
            cookies.push(format!("{name}={value}"));
        }
    }

    for (domain, path, name) in expired {
        let _ = conn.execute(
            "DELETE FROM cookies WHERE domain = ?1 AND path = ?2 AND name = ?3",
            params![domain, path, name],
        );
    }
    cookies
}
