<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 完整架构文档与前端界面设计包（v2.1.4 · 终审零漂移版）
状态：LGTM — APPROVED FOR IMPLEMENTATION（已通过 Google Engineering Design Doc、CR-01～CR-26 与 LRR 全量审查，可供小级别编码模型直接零猜测实施） 视觉权威规则：所有色彩、深色明度与主题取值唯一以 docs/06_FRONTEND_UI_DESIGN_SPEC_V2_1.md 第 1 节 CSS Tokens 与 UI-07 / UI-08 为准（暖纸陶土默认色 clay #9c6a4a + 五色系 + 零阴影深色）；UI-01～UI-06 仅作页面布局与交互结构参考，严禁吸取旧靛蓝 #2B59C3。
## 目录结构
aidulc-v2.1.4-docs/
├── README.md                                     # 本总索引与小模型实施指南
├── docs/
│   ├── 01_ARCH_V2_1_BLUEPRINT.md                 # 架构总蓝图、Schema v43 完整 SQL DDL 与 IndexedDB v3 规则
│   ├── 02_MODULES_IO_AND_API_V2_1.md             # 12 模块进口/出口、API 契约、内部执行流水线与必测用例矩阵
│   ├── 03_WORD_LIBRARY_AND_STATS_V2_1.md         # 纯词库、整数排序公式、熟词僻义多语境、生词反哺与语料自测
│   ├── 04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md   # 4 档断点、8 层防错层、三模式与 iOS 锁屏听书、备料中心入口
│   ├── 05_IMPLEMENTATION_WBS_V2_1.md             # 18 个原子 WP 实施路线图（严格依赖顺序，M4-5 收官发版）
│   ├── 06_FRONTEND_UI_DESIGN_SPEC_V2_1.md        # 全套前端界面设计档（暖纸陶土/深色/五色系/儿童/三模式/全状态）
│   └── 07_ARCH_AND_UX_REVIEW_V2_1.md             # Google 工程标准设计与 CR-01～CR-26、LRR 审查报告
└── design/
└── mockups/
├── UI-01_ipad_desktop_reader.jpg         # iPad & 桌面阅读器 + 右侧非阻塞查词抽屉（布局参考）
├── UI-02_desktop_word_library.jpg        # 桌面纯词库与点击频次统计台（布局参考）
├── UI-03_iphone_mobile_3up.jpg           # iPhone 390×844 三联稿（布局参考）
├── UI-04_admin_prep_hub.jpg              # 管理中枢「备料中心（Prep Hub）」（布局参考）
├── UI-05_reader_three_modes.jpg          # 阅读器显式三模式（精读盲读 / 逐句跟读 / 夜间息屏听书）
├── UI-06_expressions_quotes_grammar.jpg  # 语料·金句·语法管理与遮盖回译自测（Desktop + iPhone）
├── UI-07_dark_theme_clay.jpg             # 【色彩权威】深色主题双联（暖炭 #211f1b + 陶土 #d9ae8c 零阴影）
└── UI-08_five_themes_palette.jpg         # 【色彩权威】五大特色色系（陶土/青苔/海蓝/蔷薇/灰蓝）与外观设置
## 小模型实施执行指南

> **本仓库已按本包安装完成**（2026-12-01）：七份规范已在 `docs/00`～`docs/07`，视觉稿在
> `design/mockups/`，旧三份 2.0 文档已 `git mv` 到 `docs/archive/v2.0/`。下面三条是给
> **下一份文档包**的安装步骤，也是本仓库的归档纪律。
> 逐 WP 落实状态以 `docs/V2_1_IMPLEMENTATION_STATUS.md` 为准（不是本文件）。
归档旧文档：将仓库旧版 docs/ARCH_V2_JELLYFIN.md、docs/V2_MODULE_PLANS.md、docs/V2_EVOLUTION_PLAN.md 移入 docs/archive/v2.0/。
拷入本目录：将 docs/* 拷入仓库 docs/，将 design/mockups/* 拷入仓库 design/mockups/。
严格逐 WP 实施：每次只让小模型领取 docs/05_IMPLEMENTATION_WBS_V2_1.md 中的 1 个 WP（从 M1-1 到 M4-5 共 18 个），对照 docs/02_MODULES_IO_AND_API_V2_1.md 第 5 节的内部流水线与必测用例编写代码，并在合入前逐条通过 docs/07_ARCH_AND_UX_REVIEW_V2_1.md 第 6 节的 CR-G1 ～ CR-G7 门禁。
