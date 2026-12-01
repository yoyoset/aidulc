<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 全套前端界面设计档（v2.1.3 · 原生暖纸陶土 + 深色 + 五色系 + 儿童模式）
版本：v2.1.4（2026-12-01 · 终版定稿 · 暖纸陶土 + 五色系 + 深色零阴影） 设计语言核心铁律：
一屏一色：全屏中性暖纸打底，唯一的强彩度留给主动作按钮或当前朗读词/当前句标线。
深色零阴影：深色主题不加阴影，层级纯粹靠 --bg-surface 与 --bg-canvas 之间 9 个明度点差（#211f1b → #292621）表达。
五色系中性不变：切换 clay 陶土（默认） / sage 青苔 / ocean 海蓝 / rose 蔷薇 / slate 灰蓝 时，暖纸中性色完全不变，只换强调色家族与朗读高亮底色。
四通道词态不打架：正文中「正在朗读 / 已在词库 / 短语习语 / Hover 查词」走四条独立视觉通道，可同时叠加而不互相遮蔽。
纸纹唯一实例：纸张微纹只允许挂在 body::before，严禁加在 .blk 句子块或卡片上（防止 3000+ span 章节重绘卡顿）。
## 一、完整 Design Tokens（直接写入 reader/styles/tokens.css）
### 1.1 浅色暖纸中性基底 + 默认 clay 陶土 强调色
:root,
:root[data-accent="clay"] {
/* 1. 暖纸中性表面（Light 默认，五色系共用不变） */
--bg-canvas: #faf7f1;               /* 应用底纸 */
--bg-surface: #fbf8f3;              /* 卡片、阅读器纸面 */
--bg-subtle: #f1ebe0;               /* 侧栏、标尺、次级面板 */
--bg-track: #ede7db;                /* 进度轨、柱状图默认底 */
--bg-topbar: rgba(250, 247, 241, 0.86);
--border-subtle: #d9d2c4;           /* 暖砂 1px 分隔线 */
--border-strong: #c2b8a6;           /* 聚焦态描边 */
--text-primary: #28241e;            /* 墨褐主文字（对比度 > 13.5:1） */
--text-secondary: #5d574e;          /* 暖炭辅助文字（对比度 > 6.8:1） */
--text-muted: #746f63;              /* 石灰元信息（对比度 > 4.6:1） */
/* 2. 默认强调色家族：clay 陶土（标志色） */
--accent-primary: #9c6a4a;
--accent-primary-hover: #7d5439;
--accent-on-primary: #ffffff;
--accent-container: #f2e3d7;        /* 侧栏选中项底 */
--accent-on-container: #4a2f1c;
--accent-hover-tint: rgba(156, 106, 74, 0.08);
--rd-reading-bg: #f0e7da;           /* 当前朗读词底色 */
/* 3. 语意状态色（克制出版级，严禁荧光刺眼色） */
--status-ok: #5d7a58;               /* 已就绪 / 已掌握（森绿） */
--status-info: #5a7687;             /* 处理中 / 同步中（蓝灰） */
--status-warn: #a5812f;             /* 今日到期 / 高频点击 / 缺模型（暖琥珀） */
--status-warn-soft: rgba(165, 129, 47, 0.10);
--status-danger: #a94e3a;           /* 失败 / 破坏性（赤陶红） */
--status-danger-border: rgba(169, 78, 58, 0.38);
--status-neutral: #9a9387;          /* 未处理 / 未分级 */
--rd-mark: #a8792e;                 /* 短语动词 / 习语 2px 下划线 */
/* 4. 暖褐层级阴影（仅 Light 模式生效） */
--elev-1: 0 1px 2px rgba(74, 47, 28, 0.08), 0 1px 3px rgba(74, 47, 28, 0.05);
--elev-2: 0 1px 2px rgba(74, 47, 28, 0.10), 0 2px 6px rgba(74, 47, 28, 0.07);
--elev-3: 0 2px 4px rgba(74, 47, 28, 0.12), 0 6px 14px rgba(74, 47, 28, 0.10);
/* 5. 纸张微纹（唯一实例挂 body::before，可在外观设置关为 0） */
--rd-grain-1: rgba(74, 47, 28, 0.014);
--rd-grain-2: rgba(74, 47, 28, 0.008);
--rd-grain-opacity: 1;
/* 6. 字体与字号（移动端输入锁定 >=16px） */
--font-sans: "Segoe UI", -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", system-ui, sans-serif;
--font-reading: Georgia, "Times New Roman", "Noto Serif", serif; /* 衬线仅用于英文原文 */
--font-mono: ui-monospace, SFMono-Regular, Consolas, Menlo, monospace;
--rd-font-size: 19px;
--rd-line-height: 1.85;
--rd-measure: 660px;
--rd-dim-opacity: 0.24;             /* 逐句模式非当前句暗化度 */
/* 7. 圆角与动效（废弃 --md-sys-radius-xl 28px） */
--radius-xs: 4px;
--radius-sm: 8px;
--radius-md: 12px;
--radius-lg: 16px;
--radius-pill: 9999px;
--md-sys-motion-fast: 0.12s;        /* 逐词高亮 linear */
--md-sys-motion-base: 0.15s;        /* 状态变色 */
--md-sys-motion-slow: 0.25s;        /* 浮层进出 */
/* 8. 布局与触控 */
--topbar-h: 52px;
--tabbar-h: 56px;
--rail-w: 72px;
--sidebar-w: 220px;
--kb-inset: 0px;
--touch-min: 44px;
/* 9. 全局 8 层 Z-Index（全仓库唯一允许数字定义处） */
--z-base: 0;
--z-sticky: 10;
--z-nav: 20;
--z-mini-player: 30;
--z-drawer: 40;
--z-backdrop: 45;
--z-modal: 50;
--z-popover: 60;
--z-toast: 70;
}
### 1.2 其余四大特色色系（仅覆写强调色，中性纸面不变）
/* sage 青苔 — 自然沉静，长读不累 */
:root[data-accent="sage"] {
--accent-primary: #61764c;
--accent-primary-hover: #4f613d;
--accent-container: #e6ecd9;
--accent-on-container: #27331c;
--accent-hover-tint: rgba(97, 118, 76, 0.08);
--rd-reading-bg: #e6ecd9;
}
/* ocean 海蓝 — 冷静专注 */
:root[data-accent="ocean"] {
--accent-primary: #4a6a80;
--accent-primary-hover: #3b5669;
--accent-container: #dce7ee;
--accent-on-container: #1b2d3a;
--accent-hover-tint: rgba(74, 106, 128, 0.08);
--rd-reading-bg: #dce7ee;
}
/* rose 蔷薇 — 温柔不张扬 */
:root[data-accent="rose"] {
--accent-primary: #96626d;
--accent-primary-hover: #7c4e58;
--accent-container: #f2e3e6;
--accent-on-container: #45232b;
--accent-hover-tint: rgba(150, 98, 109, 0.08);
--rd-reading-bg: #f2e3e6;
}
/* slate 灰蓝 — 最克制 */
:root[data-accent="slate"] {
--accent-primary: #5a6673;
--accent-primary-hover: #47525e;
--accent-container: #e2e6ea;
--accent-on-container: #222930;
--accent-hover-tint: rgba(90, 102, 115, 0.08);
--rd-reading-bg: #e2e6ea;
}
### 1.3 深色主题（零阴影 · 9 明度点差）+ 五色系深色配对 + 夜间 OLED 听书 + 儿童模式
/* 深色暖炭基底（零阴影，层级靠 #211f1b -> #292621 明度差） */
:root[data-theme="dark"] {
--bg-canvas: #211f1b;
--bg-surface: #292621;              /* +9 明度点抬升 */
--bg-subtle: #171512;               /* 深沉侧栏/标尺底 */
--bg-track: #3a352c;
--bg-topbar: rgba(33, 31, 27, 0.86);
--border-subtle: #4a443b;
--border-strong: #625a4e;
--text-primary: #e8e2d6;
--text-secondary: #aca598;
--text-muted: #a29c8f;
--elev-1: none;
--elev-2: none;
--elev-3: none;
--rd-dim-opacity: 0.30;
--rd-grain-1: rgba(232, 226, 214, 0.010);
--rd-grain-2: rgba(232, 226, 214, 0.006);
/* 默认 clay 深色强调 */
--accent-primary: #d9ae8c;
--accent-primary-hover: #e4c1a5;
--accent-on-primary: #452c1b;
--accent-container: #3d2e22;
--accent-on-container: #f2e3d7;
--rd-reading-bg: #4a3a28;
}
:root[data-theme="dark"][data-accent="sage"]  { --accent-primary: #b3c79a; --accent-on-primary: #1e2914; --accent-container: #2a3420; --rd-reading-bg: #2f3b24; }
:root[data-theme="dark"][data-accent="ocean"] { --accent-primary: #a3c1d6; --accent-on-primary: #132430; --accent-container: #1f2e3a; --rd-reading-bg: #223442; }
:root[data-theme="dark"][data-accent="rose"]  { --accent-primary: #d3a6b1; --accent-on-primary: #381b22; --accent-container: #382329; --rd-reading-bg: #42282f; }
:root[data-theme="dark"][data-accent="slate"] { --accent-primary: #b0bac5; --accent-on-primary: #1a2128; --accent-container: #262d35; --rd-reading-bg: #2b333c; }
/* 夜间息屏听书纯黑 OLED 覆写 */
.mode-night-listen {
--bg-canvas: #0D0D0C;
--bg-surface: #171614;
--text-primary: #e8e2d6;
--text-secondary: #9a9387;
}
/* 儿童大字模式（仅改 4 个变量，不新增业务选择器，屏幕零冗余按钮） */
:root[data-kid="1"] {
--rd-font-size: 27px;
--rd-line-height: 2.1;
--rd-measure: 780px;
--rd-dim-opacity: 0.42;
}
### 1.4 纸纹唯一实例与性能 Lint 铁律
body::before {
content: "";
position: fixed;
inset: 0;
z-index: var(--z-base);
pointer-events: none;
opacity: var(--rd-grain-opacity);
background-image:
repeating-linear-gradient(90deg, var(--rd-grain-1) 0 1px, transparent 1px 3px),
repeating-linear-gradient(24deg, var(--rd-grain-2) 0 2px, transparent 2px 7px);
}

Lint 硬规则（写入 scripts/check.ps1）：禁止在 .blk 及其子元素上写 backdrop-filter 与 background-image；阅读器逐帧高亮只允许 background-color（0.12s linear）与节奏线 translate3d + scaleX。
## 二、全局 DOM 骨架与多端壳层布局
<div id="app" data-tier="phone|landscape|tablet|desktop">
<aside id="app-rail" aria-label="主导航"></aside>   <!-- Tablet(72px) / Desktop(220px) -->
<div id="app-shell">
<header id="app-topbar"></header>                <!-- 高 52px + safe-area-top，进入阅读器时隐藏（零层导航） -->
<main id="app-main" tabindex="-1"></main>        <!-- 唯一纵向滚动容器 -->
<nav id="app-tabbar" aria-label="底部导航"></nav> <!-- Phone(<600px) 固定 3 Tab：书库 / 词库 / 我的 -->
</div>
</div>
<div id="overlay-root"></div>                        <!-- OverlayManager 唯一挂载点 -->
<div id="toast-root" aria-live="polite"></div>       <!-- 固定深底 #37322a 白字 #f5f0e7，底部居中 2.5s -->

## 三、六大核心页面界面设计规范
### 页面 1：登录与首次建管（#/login、#/setup）
暖纸居中卡片（最大宽 400px），Jellyfin 式 2 列成员头像卡（高 >=72px），选中项用 --accent-container + 2px --accent-primary 边框。pin_less=true 幼儿账户隐藏密码框直接点击进入。
### 页面 2：书库（#/books）与书详情抽屉（#drawer-book-detail）
单列表 + 分段状态筛选：全部 | 在读 | 未读 | 已读末章 + 语种/标签胶囊 + 搜索框。管理员右上角显示「+ 备料/入库」直达 #/dashboard?tab=prep。
书卡规格：border: 1px solid var(--border-subtle); border-radius: var(--radius-lg); background: var(--bg-surface); box-shadow: var(--elev-1)；每卡最多 1 个主按钮（--accent-primary 药丸形 9px 20px）；状态徽章（已就绪 / 处理中）不可点击。
书详情抽屉：Phone 走 Bottom Sheet（78dvh），Tablet/Desktop 走右侧 380px 抽屉；仅含只读信息 + 「开始/继续阅读」+ 「离线下载/释放缓存」，零管理按钮。
### 页面 3：播放器 / 阅读器（#/reader/:bookId）—— 零层导航 + 显式三模式
进入阅读器时隐藏应用顶栏（Esc 返回，左上返回键轻量常驻），顶栏固定三态切换胶囊：精读 | 跟读 | 听书，共享版心（660px / 儿童 780px）与四通道词态：
精读模式（read）：
默认「仅英文 + 点句显译（或模糊遮罩 blur(4.5px) 点击揭开）」，底部三档译文切换（仅英文 / 中英对照 / 仅译文）。
四通道词态：正在朗读（--rd-reading-bg）、已在词库（1px 下划线）、短语习语（2px --rd-mark 下划线）、Hover 查词（--accent-hover-tint）。
点词打开查词 Sheet（#drawer-dict）并自动记 lookup 事件（累计 3 次亮暖琥珀晋升条）；划句弹出 --z-popover 四分类采集条（短语/金句/语法/AI 精析）。
跟读模式（shadow）：
非当前句压暗至 --rd-dim-opacity（Light 0.24 / Dark 0.30 / Kid 0.42），当前句左侧 2px --accent-primary 标线 + 放大居中白卡。
参数是预设不是旋钮：底部跟读栏直接给出 4 个预设胶囊：听懂 | 跟读 | 复述 | 孩子（如「跟读 = 重复 3 遍 · 句末留白 1.0 秒 · 0.9×」）+ A-B 循环 + 微调 浮层 + 可选纯前端本机录音回放对比。
夜间息屏听书模式（listen）：
切换 .mode-night-listen（纯黑 OLED #0D0D0C），大号居中封面 + 书名 + 当前章节 + 睡眠定时倒计时胶囊（15 / 30 / 60 分钟 / 本章末）+ 超大单手播放键与 -15s / +15s、上/下一章。
### 页面 4：纯词库与语料台（#/words）—— 零歌单、点击排序 + 语料自测
顶栏右侧主按钮「开始背词（N 词）」+ 双切页胶囊 词库 | 语料·金句·语法。
词库视图：4 联 KPI 卡（总词数 / 今日新加 / 今日点击 / 待复习）+ 当前在读书高亮横幅 + 4 排序下拉（默认 当前阅读优先）/ 4 筛选胶囊。词头用 --font-reading 衬线体，释义与元信息用 sans/mono；每条带原句上下文（左侧 2px --accent-primary 竖线）与暖琥珀点击徽标（点 7 次）；右栏近 7 天柱状图仅当天柱用 --accent-primary，其余 --bg-track（严守一屏一色）。
全屏背词执行器：翻卡自测（点卡/Space 翻面 + 4 档评分按钮）与 听词连播（TTS 连播 + 睡眠定时 + MediaSession）一键切换。
语料·金句·语法视图：4 分类筛选 + 结构化卡片（短语高亮 + AI 语法析 + 跳回原书）+ 全屏「遮盖回译自测」。
### 页面 5：我的与外观主题设置（#/me）
个人资料卡 + 管理员直达「管理中枢」大卡片（仅 admin）+ 同步连接状态面板 + 外观与主题卡（浅色/深色/跟随系统 + 五色系色块切换 clay/sage/ocean/rose/slate + 纸张微纹开关 + 儿童大字开关） + 本机倍速/蓝牙延迟偏好 + 退出登录。
### 页面 6：管理中枢（#/dashboard · 仅 admin）
左侧纵列 5 大分区（选中项 = 左 2px --accent-primary 竖线 + --accent-container 底）：书库管理 · 备料中心（Prep Hub）· 成员与权限 · AI 与词典 · 存储与热备。
备料中心：3 大入库卡（Windows 本地 aidulc-prep:// 一键启动 / Colab 跳转与配置复制 / .bookpack.zip 拖拽直传）+ 随手精读短文粘贴卡 + 在线备料节点状态（9 段流水条）+ 制片密钥 + 最近 20 条入库流水。
## 四、全套 8 组高保真视觉设计稿对照清单
视觉权威优先级铁律（小模型必读）：所有色彩、背景、高亮底色、阴影与深色明度取值，唯一以本文第 1 节 CSS Tokens 及 UI-07 / UI-08 为准。早期生成的 UI-01～UI-06 仅作页面信息架构、组件间距、断点排版与交互结构参考，严禁从旧图中吸取靛蓝色 #2B59C3。

| 编号 | 视觉稿内容 | 文件名（位于 design/mockups/） |
|---|---|---|
| UI-01 | iPad & 桌面阅读器 + 右侧停靠查词抽屉 | UI-01_ipad_desktop_reader.jpg |
| UI-02 | 桌面纯词库与点击频次统计台（无歌单） | UI-02_desktop_word_library.jpg |
| UI-03 | iPhone 390×844 移动端三联（书库 / 阅读器查词 Sheet / 背词翻卡） | UI-03_iphone_mobile_3up.jpg |
| UI-04 | 管理中枢「备料中心（Prep Hub）」后台界面 | UI-04_admin_prep_hub.jpg |
| UI-05 | 阅读器显式三模式对照（精读 / 逐句跟读 / 夜间息屏听书） | UI-05_reader_three_modes.jpg |
| UI-06 | 语料·金句·语法管理与遮盖回译自测（Desktop + iPhone） | UI-06_expressions_quotes_grammar.jpg |
| UI-07 | 深色主题双联（暖炭 #211f1b + 陶土 #d9ae8c 零阴影明度层级） | UI-07_dark_theme_clay.jpg |
| UI-08 | 五大特色色系（陶土/青苔/海蓝/蔷薇/灰蓝）与外观主题设置系统 | UI-08_five_themes_palette.jpg |

