//! 环境变量读取与解密（压测引擎与集群节点共用）。

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};

use astroman_proto::logging;
use astroman_proto::secret::{self, AAD_ENV};
use astroman_proto::util::err;

/// 标准 Base64 编码（Basic 认证使用）
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let value = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((value >> 18) & 63) as usize] as char);
        out.push(TABLE[((value >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((value >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(value & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn load_vars(conn: &Connection, env_id: i64) -> Result<HashMap<String, String>, String> {
    Ok(load_vars_with_secrets(conn, env_id)?.0)
}

/// 同时返回变量与需要脱敏的密钥名（`is_secret = 1`）
///
/// 敏感值在库里是密文，这里是**唯一**的解密出口：前端永远拿不到明文。
pub fn load_vars_with_secrets(
    conn: &Connection,
    env_id: i64,
) -> Result<(HashMap<String, String>, HashSet<String>), String> {
    let mut stmt = conn
        .prepare(
            "SELECT \"key\", value, is_secret FROM env_variables
             WHERE env_id = ?1 ORDER BY sort_order ASC, id ASC",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map(params![env_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                row.get::<_, i64>(2).unwrap_or(0),
            ))
        })
        .map_err(err)?;

    let mut vars = HashMap::new();
    let mut secrets = HashSet::new();
    for item in rows {
        let (key, value, is_secret) = item.map_err(err)?;
        if key.is_empty() {
            continue;
        }
        let value = if is_secret != 0 {
            secrets.insert(key.clone());
            let plain = secret::decrypt(AAD_ENV, &value);
            // 登记脱敏清单：日志 / 诊断包落盘前统一替换（4.0.5）
            logging::register_secret(&plain);
            plain
        } else {
            value
        };
        vars.insert(key, value);
    }
    Ok((vars, secrets))
}
