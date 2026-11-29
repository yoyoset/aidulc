/**
 * services/misc_service.js —— 杂项用例层 (M 系列: 诊断/运行时配置)
 * 承载 settings_view 曾直接裸 invoke 的 log_path / components_health / runtime_config
 */
(function (global) {
  'use strict';

  const MiscService = {
    logPath() { return AiduBridge.invoke('log_path'); },
    componentsHealth() { return AiduBridge.invoke('components_health'); },
    runtimeConfig() { return AiduBridge.invoke('runtime_config'); },
    // 2026-11-29 (Rev.2): 运行形态/模块声明; 公开能力只用于启动判定
    runtimeCapabilities() { return AiduBridge.invoke('runtime_capabilities'); },
    publicCapabilities() { return AiduBridge.publicCapabilities(); },
    ensureWebLogin() { return AiduBridge.ensureWebLogin(); },
    // K11 (2026-08-14): 应用本体版本号——之前界面完全没有出口显示
    appVersion() { return AiduBridge.invoke('app_version'); },
    // D4 (2026-11-15): 检查更新 —— 只在用户点按钮时联网一次, 返回 {current, latest, newer, url}
    appCheckUpdate() { return AiduBridge.invoke('app_check_update'); },
    openPath(path) { return AiduBridge.openPath(path); },
    // P1.2: 书库位置("...存放在哪"的产品化入口, 见 docs/ROADMAP.md P1)
    libraryDirGet() { return AiduBridge.invoke('library_dir_get'); },
    // UX5 #4 (2026-08-13): 书库位置 = 数据根 —— 健康状态 (存在/可写/原因, 绿/红徽章)
    libraryRootStatus() { return AiduBridge.invoke('library_root_status'); },
    // UX5 修正: 书库(jobs_out)不在数据根下 → 收拢进数据根
    libraryOutConsolidate() { return AiduBridge.invoke('library_out_consolidate'); },
    // UX5 #4: 首次向导推荐的数据根 (我的文档/aidulc)
    dataRootRecommended() { return AiduBridge.invoke('data_root_recommended'); },
    // P0-1 (2026-11-09): 启动时检查数据根指针是否失效 (missing/pointer/fallback)
    dataRootStatus() { return AiduBridge.invoke('data_root_status'); },
    // P0-1: 改用默认位置 —— 清除数据根指针 (下次启动回默认数据目录)
    dataRootForgetPointer() { return AiduBridge.invoke('data_root_forget_pointer'); },
    // S2 (2026-11-15): 每日数据库快照 —— 列出 / 暂存恢复 (重启后生效)
    snapshotList() { return AiduBridge.invoke('snapshot_list'); },
    snapshotRestore(date) { return AiduBridge.invoke('snapshot_restore', { date }); },
    libraryDirPick() { return AiduBridge.invoke('library_dir_pick'); },
    libraryDirPickAndSet(newDir) { return AiduBridge.invoke('library_dir_pick_and_set', { newDir: newDir || null }); },
    // L7 (2026-08-11): 扫描/登记外部书库目录 (不复制不移动文件)
    libraryDirScan(dir) { return AiduBridge.invoke('library_dir_scan', { dir }); },
    libraryDirImport(packs) { return AiduBridge.invoke('library_dir_import', { packs }); },
    // J0 (2026-08-11): 数据目录现状 / 迁移 dry-run / 执行迁移
    dataMigrationStatus() { return AiduBridge.invoke('data_migration_status'); },
    dataMigrationDryRun() { return AiduBridge.invoke('data_migration_dry_run'); },
    dataMigrationRun() { return AiduBridge.invoke('data_migration_run'); },
    // K3 (2026-08-11): 在线 AI 引擎配置 (endpoint + model; key 存 Credential Manager)
    onlineConfigGet() { return AiduBridge.invoke('online_config_get'); },
    onlineConfigSet(endpoint, model, apiKey, lookupEnabled, wholeBookEnabled) {
      return AiduBridge.invoke('online_config_set', {
        endpoint, model, apiKey: apiKey || null,
        lookupEnabled: lookupEnabled == null ? null : !!lookupEnabled,
        wholeBookEnabled: wholeBookEnabled == null ? null : !!wholeBookEnabled,
      });
    },
    onlineConfigTest(endpoint, model, apiKey) { return AiduBridge.invoke('online_config_test', { endpoint, model, apiKey: apiKey || null }); },
    // UX5 #6 (2026-08-13): 清除在线引擎 key (删 Credential Manager 里的 key)
    onlineConfigClearKey() { return AiduBridge.invoke('online_config_clear_key'); },
    // 2026-11-29 (Rev.2 §3.5): 备料台推送到 13
    remotePushGet() { return AiduBridge.invoke('remote_push_config_get'); },
    remotePushSet(serverUrl, token) { return AiduBridge.invoke('remote_push_config_set', { serverUrl: serverUrl || '', token: token == null ? null : token }); },
    remotePushTest(serverUrl, token) { return AiduBridge.invoke('remote_push_test', { serverUrl: serverUrl || null, token: token == null ? null : token }); },
    // 2026-11-29 (Rev.2 §3.6): 桌面运行形态 (重启生效)
    appModeGet() { return AiduBridge.invoke('app_mode_get'); },
    appModeSet(mode) { return AiduBridge.invoke('app_mode_set', { mode }); },
    // R3.4: 一键安装文档解析器 PyMuPDF
    docParserInstall() { return AiduBridge.invoke('doc_parser_install'); },
    // 2026-08-20: 打开书时探测显卡占用 (用户本地查词被外部 llama-server 挤占显存排查出的功能)
    gpuStatus() { return AiduBridge.invoke('gpu_status'); },
    gpuKillProcess(pid) { return AiduBridge.invoke('gpu_kill_process', { pid }); },
    // 2026-08-21 (查词三层重构, 用户: "设置里增加字典文件的选择"): 导入自定义
    // 词典文件到全局基底 + 查基底统计(种子/自己积累各多少词)。
    // 2026-09-04: dictBaseImportFile 加 label(默认前端传文件名)——每次导入记成
    // 一个可列出/可单独删除的"词典源"(用户: "可以加多个词典")。
    dictBaseImportFile(path, label) { return AiduBridge.invoke('dict_base_import_file', { path, label: label || null }); },
    dictBaseStats() { return AiduBridge.invoke('dict_base_stats'); },
    dictBaseSourcesList() { return AiduBridge.invoke('dict_base_sources_list'); },
    dictBaseSourceDelete(sourceId) { return AiduBridge.invoke('dict_base_source_delete', { sourceId }); },
  };

  global.AiduMiscService = MiscService;
})(window);
