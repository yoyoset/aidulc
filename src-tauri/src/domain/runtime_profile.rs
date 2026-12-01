//! domain/runtime_profile.rs —— 运行形态与模块装配的唯一真相源 (2026-11-29)
//!
//! 背景: 2026-11-28 第一版 Docker 服务端靠前端 `local_gpu_prep` 标志隐藏入口,
//! 桌面端与服务端各写一份能力声明, 两个真相源必然漂移。这里把 `features → mode →
//! modules` 的推导收敛成**零 IO 纯函数**: 桌面命令 `runtime_capabilities` 与服务端
//! `/api/invoke/runtime_capabilities` 都调它, 前端只消费结果里的 `modules`。
//!
//! 关键取舍 (Rev.2 §3.1 R13):
//! - **模块成员只由 `Mode` 决定**, 与 `Features` 无关。features 只控制页面内细粒度
//!   控件 (例如查词面板是否显示"本地模型"), 不参与挂载哪个路由 —— 否则"有没有
//!   显卡"会变成第二个模块真相源, 无 GPU 桌面端会静默少掉备料台 (Rev.2 §3.6 明确
//!   不允许这样)。`modules_depend_only_on_mode` 单测锁死这条。
//! - 服务端恒为 `reader-server` (编译期 feature 决定), 不做硬件探测; 桌面端 `mode`
//!   来自 config.toml 的 `app_mode`。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 对外 API 契约版本 (与 `/api/v1` 的 v1 对齐)。改动语义时才能升。
pub const API_VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[serde(rename = "desktop-full")]
    DesktopFull,
    #[serde(rename = "prep-workbench")]
    PrepWorkbench,
    #[serde(rename = "reader-server")]
    ReaderServer,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::DesktopFull => "desktop-full",
            Mode::PrepWorkbench => "prep-workbench",
            Mode::ReaderServer => "reader-server",
        }
    }

    /// 解析 config.toml 里的字符串; 未知/空值退回 `desktop-full` (现状行为,
    /// 不能让一个拼错的配置把用户关进残缺界面)。
    pub fn parse_lossy(s: &str) -> Mode {
        match s.trim() {
            "prep-workbench" => Mode::PrepWorkbench,
            "reader-server" => Mode::ReaderServer,
            _ => Mode::DesktopFull,
        }
    }

    pub fn runtime(self) -> &'static str {
        match self {
            Mode::ReaderServer => "server",
            _ => "desktop",
        }
    }
}

/// 能力标志。**只增不改不删** (Rev.2 §3.1-3): 旧前端读不到的字段最多是 None,
/// 删字段会让已装前端直接 TypeError。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct Features {
    /// 本构建能否在本机跑备料 (桌面构建 = true; 服务端镜像不含 Python/CUDA = false)。
    /// 注意这不是"这台机器有没有显卡"—— 无显卡的桌面端仍然可以跑备料 (CPU), 只是慢。
    pub local_gpu_prep: bool,
    pub local_llm_dict: bool,
    pub local_tts_daemon: bool,
    pub local_models: bool,
    pub native_file_dialog: bool,
    pub data_root_management: bool,
    pub book_upload_import: bool,
    pub remote_push: bool,
    pub auth_required: bool,
    pub audio_aac: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self::desktop()
    }
}

impl Features {
    /// 桌面构建 (desktop-full / prep-workbench 共用): 本地备料、本地模型、原生弹窗全在。
    /// `remote_push` 在 Phase 3 前为 false; `audio_aac` 只在服务端转码服务存在时才为 true。
    pub fn desktop() -> Self {
        Self {
            local_gpu_prep: true,
            local_llm_dict: true,
            local_tts_daemon: true,
            local_models: true,
            native_file_dialog: true,
            data_root_management: true,
            book_upload_import: true,
            remote_push: true,
            auth_required: false,
            audio_aac: false,
        }
    }

    /// 服务端部署形态: 镜像里没有 Python / CUDA / 模型 / 原生弹窗,
    /// 也不管理数据目录 (卷是部署方的事)。
    pub fn server(auth_required: bool, audio_aac: bool) -> Self {
        Self {
            local_gpu_prep: false,
            local_llm_dict: false,
            local_tts_daemon: false,
            local_models: false,
            native_file_dialog: false,
            data_root_management: false,
            book_upload_import: true,
            remote_push: false,
            auth_required,
            audio_aac,
        }
    }
}

/// 模块注册表 —— 前端路由与导航的唯一权威 (Rev.2 §3.1-2)。
///
/// 返回顺序就是导航顺序。`features` 参数保留在签名里是为了避免调用方以后又各自
/// 推导; 当前实现**刻意不用它**, 见文件头注释。
pub fn derive(mode: Mode, _f: &Features) -> Vec<&'static str> {
    match mode {
        // 2.0 (阶段3): Windows 桌面端收敛为 Prep Studio —— 只保留"做书 / 预览 / 设置"。
        // 个人生词本与阅读进度不再在桌面上维护 (那是 Client 的事)。
        Mode::DesktopFull => vec!["library", "reader", "prep", "settings", "wizard"],
        Mode::PrepWorkbench => vec!["library", "reader", "prep", "settings", "wizard"],
        Mode::ReaderServer => vec![
            "bookshelf",
            "words",
            "study",
            "reader",
            "vocab",
            "me",
            "admin",
        ],
    }
}

/// 完整能力声明 (`runtime_capabilities` / invoke)。字段只增不改不删。
pub fn capabilities(
    mode: Mode,
    scope: Option<&str>,
    f: &Features,
    ai_configured: bool,
    ai_enabled: bool,
    ai_model: &str,
) -> Value {
    json!({
        "runtime": mode.runtime(),
        "mode": mode.as_str(),
        "api_version": API_VERSION,
        "scope": scope,
        "modules": derive(mode, f),
        "features": f,
        "bookpack_schema": {
            "min": 1,
            "max": crate::domain::bookpack::SUPPORTED_SCHEMA_VERSION,
        },
        "ai_lookup": {
            "configured": ai_configured,
            "enabled": ai_enabled,
            "model": ai_model,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_is_prep_studio_only() {
        // 2.0 阶段3: 桌面端收敛为 Prep Studio —— 做书/预览/设置, 不再带个人生词本。
        let m = derive(Mode::DesktopFull, &Features::desktop());
        for id in ["library", "reader", "prep", "settings", "wizard"] {
            assert!(m.contains(&id), "desktop-full 缺 {id}: {m:?}");
        }
        assert!(!m.contains(&"vocab"), "个人生词本属于 Client, 桌面不再挂载");
        assert!(!m.contains(&"bookshelf"), "桌面端不应有纯净书架");
        assert!(!m.contains(&"admin"), "桌面端用设置页, 不挂管理中心");
    }

    #[test]
    fn prep_workbench_is_production_minus_vocab() {
        let m = derive(Mode::PrepWorkbench, &Features::desktop());
        assert!(!m.contains(&"vocab"));
        assert!(m.contains(&"library"));
        assert!(m.contains(&"reader"), "备料完要能预览校对");
        assert!(m.contains(&"prep"));
    }

    #[test]
    fn reader_server_has_no_production_entries() {
        let m = derive(Mode::ReaderServer, &Features::server(true, false));
        assert_eq!(
            m,
            vec![
                "bookshelf",
                "words",
                "study",
                "reader",
                "vocab",
                "me",
                "admin"
            ]
        );
        assert!(m.contains(&"me"), "reader 角色必须有可达的「我的」");
        for forbidden in ["library", "prep", "settings", "wizard"] {
            assert!(!m.contains(&forbidden), "服务端不应挂载 {forbidden}");
        }
    }

    #[test]
    fn modules_depend_only_on_mode_not_features() {
        // 无显卡/无本地模型的桌面端仍然要能进备料台 (Rev.2 §3.6):
        // 静默隐藏只适用于服务端这种"确定不可能"的场景。
        let bare = Features {
            local_gpu_prep: false,
            local_llm_dict: false,
            local_tts_daemon: false,
            local_models: false,
            ..Features::desktop()
        };
        assert_eq!(
            derive(Mode::DesktopFull, &bare),
            derive(Mode::DesktopFull, &Features::desktop())
        );
    }

    #[test]
    fn parse_mode_is_lossy_to_desktop_full() {
        assert_eq!(Mode::parse_lossy("prep-workbench"), Mode::PrepWorkbench);
        assert_eq!(Mode::parse_lossy(" reader-server "), Mode::ReaderServer);
        assert_eq!(Mode::parse_lossy("typo"), Mode::DesktopFull);
        assert_eq!(Mode::parse_lossy(""), Mode::DesktopFull);
    }

    #[test]
    fn capabilities_json_has_stable_contract_fields() {
        let v = capabilities(
            Mode::ReaderServer,
            Some("admin"),
            &Features::server(true, false),
            true,
            true,
            "deepseek-chat",
        );
        assert_eq!(v["runtime"], "server");
        assert_eq!(v["mode"], "reader-server");
        assert_eq!(v["api_version"], API_VERSION);
        assert_eq!(v["scope"], "admin");
        assert_eq!(v["bookpack_schema"]["max"], 1);
        assert_eq!(v["ai_lookup"]["configured"], true);
        assert_eq!(v["features"]["local_gpu_prep"], false);
        assert_eq!(v["features"]["book_upload_import"], true);
        // 解析回来的模块数组不能带引用/顺序问题
        assert_eq!(v["modules"][0], "bookshelf");
    }
}
