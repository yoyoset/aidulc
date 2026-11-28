//! services/process.rs —— 跨平台子进程辅助 (隐藏 Windows 控制台窗口)

/// 在 Windows 上附加 CREATE_NO_WINDOW，防止 GUI 子进程闪出控制台黑框；
/// 非 Windows 平台为空操作。
pub fn apply_no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
