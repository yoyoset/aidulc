//! server/acl.rs —— 命令 → 所需作用的静态表 (Rev.2 §四-2, 2026-11-29)
//!
//! **默认拒绝**: 没列出来的命令一律要求 admin。这样新加命令不会意外对 reader 开放,
//! 代价是忘记登记时管理员仍能用、普通设备拿到 403 (立刻可发现, 而不是静默越权)。
//!
//! 注意这里管的是 `/api/invoke/*` 这条内部 RPC; `/api/v1/*` 每个路由自己声明作用域
//! (Phase 3 起), 但同样复用它判定。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Admin,
    Reader,
    Push,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "admin" => Some(Scope::Admin),
            "reader" => Some(Scope::Reader),
            "push" => Some(Scope::Push),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Admin => "admin",
            Scope::Reader => "reader",
            Scope::Push => "push",
        }
    }
}

/// 命令要求的最低能力。`AnyAuth` = 任何一种有效设备令牌都能调 (启动探测/日志)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    AnyAuth,
    Reader,
    Push,
    Admin,
}

pub fn required(cmd: &str) -> Access {
    // -- 任何已鉴权设备 (启动/日志/纯只读维护信息) --
    match cmd {
        "runtime_capabilities"
        | "runtime_config"
        | "app_version"
        | "boot_ping"
        | "log_from_frontend"
        | "log_path"
        | "components_health"
        | "hardware_detect"
        | "gpu_status"
        | "batch_list"
        | "job_list"
        | "models_list"
        | "models_recommend"
        | "models_download_status"
        | "wizard_state" => return Access::AnyAuth,
        _ => {}
    }

    // -- 阅读端: 读书/查词/生词/摘录/进度/阅读偏好 --
    match cmd {
        "library_list"
        | "library_open"
        | "edition_lookup"
        | "load_bookpack"
        | "load_bookpack_chapter"
        | "read_audio"
        | "read_audio_range"
        | "read_image"
        | "bookmarks_list"
        | "reading_save"
        | "reading_get"
        | "reading_stats"
        | "highlights_list"
        | "highlights_save"
        | "highlights_remove"
        | "highlight_tag_list"
        | "highlight_tag_create"
        | "highlight_tag_rename"
        | "highlight_tag_delete"
        | "timing_offsets_list"
        | "timing_offset_set"
        | "timing_offset_reset"
        | "word_lookup"
        | "word_lookup_online"
        | "word_lookup_online_confirm"
        | "dict_daemon_reset"
        | "dict_list"
        | "dict_search"
        | "dict_remove"
        | "dict_base_stats"
        | "dict_base_sources_list"
        | "add_vocab"
        | "vocab_all"
        | "vocab_search"
        | "vocab_remove"
        | "vocab_common_preview"
        | "vocab_remove_common"
        | "vocab_backlog_preview"
        | "vocab_backlog_spread"
        | "vocab_restore"
        | "srs_preview"
        | "srs_grade"
        | "users_list"
        | "profile_list"
        | "settings_get"
        | "settings_upsert"
        | "online_config_get"
        | "transfer_export"
        | "sync_status"
        | "sync_now"
        | "sync_pull_now" => return Access::Reader,
        _ => {}
    }

    // -- 推送端: 只用于建书, 不许读阅读数据 --
    match cmd {
        "book_push_probe" => return Access::Push,
        _ => {}
    }

    // -- 其余 (改配置/删数据/发令牌/增删成员/同步后端) 一律管理员 --
    Access::Admin
}

pub fn allows(scope: Scope, access: Access) -> bool {
    match (scope, access) {
        (Scope::Admin, _) => true,
        (Scope::Reader, Access::Reader) => true,
        (Scope::Reader, Access::AnyAuth) => true,
        (Scope::Push, Access::Push) => true,
        (Scope::Push, Access::AnyAuth) => true,
        _ => false,
    }
}

pub fn is_allowed(scope: Scope, cmd: &str) -> bool {
    allows(scope, required(cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_deny_is_admin() {
        // 没登记的新命令 → 管理员专属 (默认拒绝原则)
        assert_eq!(required("some_new_admin_command"), Access::Admin);
        assert!(!is_allowed(Scope::Reader, "some_new_admin_command"));
        assert!(!is_allowed(Scope::Push, "some_new_admin_command"));
        assert!(is_allowed(Scope::Admin, "some_new_admin_command"));
    }

    #[test]
    fn reader_cannot_change_config_or_delete_books() {
        for cmd in [
            "online_config_set",
            "online_config_test",
            "online_config_clear_key",
            "library_remove",
            "library_book_set_profile",
            "users_create",
            "users_delete",
            "profile_upsert",
            "profile_delete",
            "dict_base_source_delete",
            "sync_backend_add",
            "transfer_import",
            "wizard_reset",
            "api_token_list",
            "api_pairing_create",
        ] {
            assert!(!is_allowed(Scope::Reader, cmd), "reader 不应能调 {cmd}");
            assert!(!is_allowed(Scope::Push, cmd), "push 不应能调 {cmd}");
            assert!(is_allowed(Scope::Admin, cmd), "admin 应能调 {cmd}");
        }
    }

    #[test]
    fn reader_can_read_and_learn() {
        for cmd in [
            "library_list",
            "load_bookpack",
            "word_lookup",
            "add_vocab",
            "srs_grade",
            "reading_save",
            "highlights_save",
            "settings_upsert",
            "transfer_export",
        ] {
            assert!(is_allowed(Scope::Reader, cmd), "reader 应能调 {cmd}");
        }
    }

    #[test]
    fn push_can_probe_but_not_read() {
        assert!(is_allowed(Scope::Push, "runtime_capabilities"));
        assert!(is_allowed(Scope::Push, "app_version"));
        assert!(!is_allowed(Scope::Push, "library_list"));
        assert!(!is_allowed(Scope::Push, "vocab_all"));
        assert!(!is_allowed(Scope::Push, "reading_get"));
    }

    #[test]
    fn scope_parse_is_strict() {
        assert_eq!(Scope::parse("reader"), Some(Scope::Reader));
        assert_eq!(Scope::parse("root"), None);
        assert_eq!(Scope::parse(""), None);
    }
}
