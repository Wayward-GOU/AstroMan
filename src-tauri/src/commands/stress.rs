//! 压测命令层：引擎实现位于 `astroman-engine`，这里只保留 Tauri 命令与事件桥接。

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use astroman_proto::models::{StressConfig, StressDone, StressProgress};
use astroman_proto::util::now_ms;

use crate::state::{AppState, StressJobDraft};

pub use astroman_engine::stress::{
    prepare_stress, run_stress_case, sanitize_error, sanitize_url, with_overlap, VarSourceItem,
};

/// 变量来源清单：本次配置引用到的每个占位符，标明「是什么、从哪来、能不能用」
#[tauri::command]
pub fn stress_var_sources(
    state: State<'_, AppState>,
    config: StressConfig,
) -> Result<Vec<VarSourceItem>, String> {
    astroman_engine::stress::stress_var_sources(state.inner(), config)
}

/// 本机并发预算与来源（auto / manual、CPU/内存/fd/能力检测）
#[tauri::command]
pub fn stress_budget_get(state: State<'_, AppState>) -> crate::state::ConcurrencyBudget {
    state.budget()
}

/// 调整预算模式；manual 时必须同时给出上限（1..=100000）
#[tauri::command]
pub fn stress_budget_set(
    state: State<'_, AppState>,
    mode: String,
    manual_limit: Option<i64>,
) -> Result<crate::state::ConcurrencyBudget, String> {
    state.set_budget(&mode, manual_limit)
}

#[tauri::command]
pub async fn stress_start(
    state: State<'_, AppState>,
    app: AppHandle,
    config: StressConfig,
) -> Result<u64, String> {
    if state.capacity.is_running() {
        return Err(
            "本机能力检测正在运行，检测期间不能启动压测；请等待检测结束或先取消检测".to_string(),
        );
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let prepared = prepare_stress(state.inner(), config.clone(), cancel)?;
    let (max_jobs, max_total) = state.stress_limits();
    let draft = StressJobDraft {
        name: prepared.name.clone(),
        target: prepared.url_text.clone(),
        target_key: prepared.target_key.clone(),
        target_keys: prepared.target_keys.clone(),
        request_ids: prepared.request_ids.clone(),
        plan_id: config.plan_id,
        request_id: config.request_id,
        concurrent: prepared.peak,
    };
    // 任务数 / 并发之和 / 同目标三项校验在同一把锁内完成
    let (job_id, job_cancel, overlaps) =
        state
            .stress_jobs
            .try_reserve(draft, max_jobs, max_total, config.ignore_overlap)?;
    let mut prepared = prepared;
    // 停止按钮走注册表：必须把注册表的取消位换成引擎实际监听的那一个
    prepared.replace_cancel(job_cancel);
    if !overlaps.is_empty() {
        prepared.config_snapshot = with_overlap(&prepared.config_snapshot, &overlaps);
    }
    let pool = state.pool.clone();
    let registry = state.stress_jobs.clone();
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        // 每秒 QPS 同步回注册表，主窗口面板无需订阅事件也能显示实时速率
        let progress_registry = registry.clone();
        let sink = move |progress: StressProgress| {
            progress_registry.set_qps(job_id, progress.rps);
            let _ = progress_app.emit("stress:progress", &progress);
        };
        let outcome =
            astroman_engine::stress::drive_stress(prepared, pool, job_id, Some(&sink), None).await;
        // 报告已落库，任务从注册表移除；窗口仍可通过 done 事件展示结果
        registry.finish(job_id);
        let elapsed_sec = outcome
            .report
            .end_time
            .unwrap_or(0)
            .saturating_sub(outcome.report.start_time.unwrap_or(0))
            as u64
            / 1000;
        let _ = app.emit(
            "stress:done",
            &StressDone {
                job_id,
                report_id: outcome.report_id,
                name: outcome.report.plan_name.clone(),
                status: outcome.report.status.clone(),
                total: outcome.report.total_requests.max(0) as u64,
                success: outcome.report.success_count.max(0) as u64,
                errors: outcome.report.error_count.max(0) as u64,
                elapsed_sec,
                message: outcome.message,
            },
        );
    });

    Ok(job_id)
}

/// 只停止指定任务；窗口 / 主面板的停止入口都走这里
#[tauri::command]
pub fn stress_stop(state: State<'_, AppState>, job_id: u64) -> Result<(), String> {
    if state.stress_jobs.cancel(job_id) {
        Ok(())
    } else {
        Err(format!("压测任务 #{job_id} 不存在或已结束"))
    }
}

/// 全部停止（退出确认后使用），返回被取消的任务数
#[tauri::command]
pub fn stress_stop_all(state: State<'_, AppState>) -> Result<usize, String> {
    Ok(state.stress_jobs.cancel_all())
}

/// 运行中任务快照：主窗口面板与窗口恢复共用，不依赖任何窗口是否打开
#[tauri::command]
pub fn stress_jobs(state: State<'_, AppState>) -> Vec<crate::state::StressJobSummary> {
    state.stress_jobs.snapshot()
}

/// 打开独立压测窗口（1.2.1）
#[tauri::command]
pub fn stress_open_window(
    app: AppHandle,
    plan_id: Option<i64>,
    job_id: Option<u64>,
    env_id: Option<i64>,
) -> Result<String, String> {
    open_stress_window(&app, plan_id, job_id, env_id)
}

/// 供命令与单实例回调共用的建窗实现
pub fn open_stress_window(
    app: &AppHandle,
    plan_id: Option<i64>,
    job_id: Option<u64>,
    env_id: Option<i64>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let label = match (job_id, plan_id) {
        (Some(id), _) => state
            .stress_jobs
            .window_label(id)
            .unwrap_or_else(|| format!("stress-job-{id}")),
        (None, Some(id)) => format!("stress-plan-{id}"),
        (None, None) => format!("stress-{}", now_ms()),
    };
    let mut url = String::from("index.html#/stress?newWindow=1");
    if let Some(id) = plan_id {
        url.push_str(&format!("&planId={id}"));
    }
    if let Some(id) = job_id {
        url.push_str(&format!("&jobId={id}"));
    }
    if let Some(id) = env_id {
        url.push_str(&format!("&envId={id}"));
    }

    let title = job_id
        .and_then(|id| {
            state
                .stress_jobs
                .snapshot()
                .into_iter()
                .find(|job| job.id == id)
                .map(|job| job.name)
        })
        .or_else(|| {
            plan_id.and_then(|id| {
                state.pool.get().ok().and_then(|conn| {
                    conn.query_row("SELECT name FROM test_plans WHERE id = ?1", [id], |row| {
                        row.get::<_, String>(0)
                    })
                    .optional()
                    .ok()
                    .flatten()
                })
            })
        })
        .map(|name| format!("压测 · {name}"))
        .unwrap_or_else(|| "压测".to_string());

    if let Some(id) = job_id {
        state.stress_jobs.set_window_label(id, &label);
    }
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return Ok(label);
    }

    let handle = app.clone();
    let thread_label = label.clone();
    std::thread::spawn(move || {
        if let Some(window) = handle.get_webview_window(&thread_label) {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        match WebviewWindowBuilder::new(&handle, &thread_label, WebviewUrl::App(url.into()))
            .title(title)
            .inner_size(1280.0, 860.0)
            .min_inner_size(960.0, 640.0)
            .build()
        {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(error) => log::warn!("创建压测窗口失败：{error}"),
        }
    });
    Ok(label)
}
