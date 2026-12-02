<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 多端响应式布局（iPhone / iPad / 窄屏）、防错层协议与备料台统一入口规范
版本：v2.1.4（2026-12-01 · 终版定稿） 定位：与 06_FRONTEND_UI_DESIGN_SPEC_V2_1.md 配套，专门约束层级防错层协议、4 档响应式断点、iPhone/iPad Safari 工程边界、以及备料中心统一入口机制。
## 一、根治「错层」：全局 8 层 Z-Index 协议与浮层互斥管理器
### 1.1 全局 Z-Index 阶梯（唯一定义位置：reader/styles/tokens.css）
硬性门禁：除 tokens.css 外，仓库内任何 .css 或 .js 文件禁止出现裸数字 z-index（由 scripts/check.ps1 正则门禁自动拦截）：

| 层级 Token | 数值 | 唯一归属组件（禁止越级） |
|---|---|---|
| --z-base | 0 | 页面主滚动内容（书库网格、词库列表、阅读器正文） |
| --z-sticky | 10 | 吸顶筛选条、章节标题吸顶条、词库按日分组头 |
| --z-nav | 20 | 顶部 App Bar、移动端底部 TabBar、iPad 左侧 Rail、阅读器底部 5 键工具条 |
| --z-mini-player | 30 | 悬浮听书/听词迷你条、跟读控制条（定位公式：bottom: calc(var(--nav-h) + env(safe-area-inset-bottom))） |
| --z-drawer | 40 | 侧滑抽屉 / 底部半屏 Sheet（书详情、查词卡、目录、书签/笔记、阅读设置、听书定时） |
| --z-backdrop | 45 | 抽屉与弹窗的半透明遮罩层（overscroll-behavior: contain 防底层滚动穿透） |
| --z-modal | 50 | 确认框与表单弹窗（批量标签、编辑词条、重置密码、备料台启动指引） |
| --z-popover | 60 | 阅读器划句快捷采集条（短语/金句/语法/批注）、下拉菜单（强制做视口边界钳制） |
| --z-toast | 70 | 全局轻提示 Toast（定位在底栏 + 安全区 + 12px 之上，pointer-events: none） |

### 1.2 全局浮层互斥管理器（reader/core/overlay_manager.js）
所有浮层组件必须统一挂入 #overlay-root 并调用 OverlayManager，禁止各自操作 document.body.appendChild：
// 小模型必须严格按此接口实现 OverlayManager
// layer 取值: 'drawer' | 'modal' | 'popover'
OverlayManager.open({ id, layer, element, onClose, lockScroll = true })
OverlayManager.close(id)
OverlayManager.closeLayer(layer)
OverlayManager.closeAll()
OverlayManager.activeIds() // 供 CDP 自动化验收断言 length === 0

5 条不可违背的状态机规则：
同层互斥：调用 open({ layer: 'drawer' }) 时，若当前已有其他 drawer 打开，先同步触发其 onClose() 并移除 DOM，再挂载新 drawer。
高阶清低阶：打开 modal 时，自动关闭所有 popover（如划句采集条）。
底层锁滚：当 drawer（Phone 断点）或 modal 打开且 lockScroll: true 时，给 #app-main 添加 .is-scroll-locked（overflow: hidden; touch-action: none）；全部关闭后自动恢复。
路由切换原子清场：Router 在任意 Hash 切换开始前，无条件调用 OverlayManager.closeAll()，确保切页后 #overlay-root.children.length === 0。
统一退出手势：点击 --z-backdrop、按 Escape 键、或 Phone 端 Bottom Sheet 顶部把手向下拖动超过 80px，均调用 OverlayManager.close(topId)。
## 二、全设备 4 档响应式断点与 iPhone / iPad 专项规范

| 档位 | CSS 媒体查询 | 典型设备 | 导航形态 | 抽屉与阅读器策略 |
|---|---|---|---|---|
| Tier 1 · Phone | max-width: 599px | iPhone SE / 14 / 15 / 16 Pro / Pixel | 底部 3-Tab 导航栏（高 56px + 安全区）+ 顶栏（高 48px） | 正文单层 padding: 0 16px；抽屉全走 Bottom Sheet（最高 78dvh，顶部带拖拽把手）；阅读器底部固定 5 键工具条 |
| Tier 2 · Phone Landscape | 600px <= width <= 767px | 手机横屏 / 小折叠屏 | 左侧窄 Rail（56px）释放垂直高度 | 正文限宽 600px 居中；抽屉改 右侧滑出（宽 340px），避免横屏底部抽屉遮住整页文字 |
| Tier 3 · Tablet（iPad 核心修复） | 768px <= width <= 1023px | iPad mini / Air / Pro 竖屏 & 分屏 | 左侧固定 Navigation Rail（72px，图标+标签） | 正文限宽 680px 居中；查词卡/书详情/语料采用 右侧停靠抽屉（360px），边看书边查词不挡正文 |
| Tier 4 · Desktop / iPad 横屏 | min-width: 1024px | Mac/Windows、iPad Pro 横屏 | 左侧完整侧边栏（220px） | 书库自适应多列网格（minmax(220px, 1fr)）；词库支持「左侧词表 + 右侧常驻详情/统计面板」双栏联动 |

### iPhone / iPad Safari 与 PWA 5 条铁律
动态视口：#app 使用 height: 100vh; height: 100dvh;，禁止用 100vh 写死导致 Safari 底部栏遮挡。
安全区：顶栏 padding-top: env(safe-area-inset-top)；底栏 padding-bottom: env(safe-area-inset-bottom)；横屏左右 env(safe-area-inset-left/right)。
软键盘避让（reader/core/viewport_guard.js）：监听 window.visualViewport.resize，计算 kb = Math.max(0, window.innerHeight - visualViewport.height - visualViewport.offsetTop)，写入 document.documentElement.style.setProperty('--kb-inset', kb + 'px')；所有底部输入框与弹窗底部增加 padding-bottom: var(--kb-inset)。
禁止自动缩放与最小热区：移动端所有输入元素 font-size: 16px；所有可点击控件 min-width: 44px; min-height: 44px。
零横向溢出：禁止在 html/body 上用 overflow-x: hidden 掩盖问题；长词/URL 强制 overflow-wrap: anywhere；所有 4 档视口必须满足 documentElement.scrollWidth <= window.innerWidth。
## 三、彻底解决「备料台不知道从哪进」：Web 备料中心（Prep Hub）
### 3.1 入口可见性设计
管理中枢一级 Tab：admin 登录进入 #/dashboard 后，导航栏第 2 个 Tab 即为 「备料中心（Prep Hub）」（路由 #/dashboard?tab=prep）。
书库空态与顶栏直达：当 admin 浏览书库（#/books）时，右上角提供次级按钮「+ 备料/入库」，一键跳转 #/dashboard?tab=prep（普通 user 角色不渲染此按钮）。
### 3.2 备料中心四大功能区块
三大入库通道卡片（并排/堆叠展示）：
通道 A · Windows 本机 GPU 备料台：点击主按钮触发 window.location.href = "aidulc-prep://open?server=" + encodeURIComponent(window.location.origin)。同时展示一行小字提示：「若 3 秒内未弹出桌面程序，说明本机尚未安装或注册备料台」，点击展开本地安装/注册指引与「复制服务器地址」按钮。
通道 B · Colab 云端制片器：主按钮直接在新标签打开 Colab Notebook 链接；旁置「一键复制配置代码片段」按钮（含当前 SERVER_URL 与粘贴 INGEST_KEY 的占位位置，避免暴露旧密钥）。
通道 C · 成品 .bookpack.zip 网页直传：点击或拖拽 .zip 文件，调用 POST /api/v1/admin/books/import-zip 并展示实时上传进度条。
在线备料节点状态卡：消费 GET /api/v1/admin/prep/overview 与 SSE prep-node-changed。绿点表示 idle（在线待命），蓝点动画表示 busy（显示当前书名、阶段如 S4 音频合成、百分比进度条），超过 60 秒无心跳自动标灰为 offline。
制片密钥（Ingest Keys）就地管理：同一页面内完成新建、一次性复制明文 Token、查看最近使用时间与吊销，不再把密钥和备料入口拆在两个地方。
最近 20 条入库流水表：展示时间、来源（本地备料台 / Colab / 网页直传）、书名、语种与标签、状态（成功 / 失败）；失败行可点开查看详细错误 JSON。
### 3.3 本地 aidulc-prep:// 自定义协议安全规范
Windows 安装包/启动脚本在 HKCU\Software\Classes\aidulc-prep 注册协议，指向 aidulc.exe "%1"（无需管理员权限）。
安全红线：唤起 URI 仅传 server 地址，严禁携带 Ingest Key 明文。Prep Studio 首次启动时引导用户输入一次 Ingest Key 并加密存本机，后续通过协议唤起自动匹配该 server 对应的本地密钥并立即发送 POST /api/v1/prep/heartbeat，1 秒内点亮 Web 端绿灯。
## 四、v2.1.2 阅读器显式三模式规范与 iOS 锁屏听书工程边界
> **2.1.5 移动端交互修订**：顶栏取消“精读 | 跟读 | 听书”三胶囊，改为单一阅读主界面；轻点句子在句下弹出单实例复用的「句操作微条」（`▶ 朗读` / `↻ 跟读` / `译 解说` / `🔖`），「息屏听书」收归左下角浮动胶囊（与全局播放键并列）。
为了彻底消除“精读、跟读、听书混在一起看不出来”的问题，三种模式共享同一章节数据与播放位置，呈现如下专注形态：

| 模式 | 核心场景与视觉形态 | 专属交互与防呆规则 |
|---|---|---|
| 精读模式（read） | 暖纸正文；默认 「仅英文 + 点句显译」（防眼睛依赖中文），底部提供三档译文开关：仅英文 / 中英对照 / 仅译文 | 开启「生词轻标（琥珀虚线下划线）」；点词查释义自动记频次；划句弹出 4 分类快捷采集条（短语/金句/语法/AI 精析） |
| 跟读模式（shadow） | 专注逐句跟读视图：当前句高亮放大居中（白底浮卡 + 波形进度），上下文句柔和淡出 | 底部专属跟读台：① 单句复读（1x / 2x / 3x / ∞）；② 跟读留白停顿（0.5x / 1.0x / 1.5x 句长自动留白，或切为「手动下一句」）；③ 语速（0.75x / 0.9x / 1.0x）；④ 可选本机录音对比（纯前端 MediaRecorder 内存临时回放对比原声，退出即销毁，不上传服务器） |
| 夜间息屏听书模式（listen） | 纯黑 OLED 护眼界面（#0D0D0C），大号封面 + 书名 + 当前章节 + 超大单手播放/暂停 + -15s / +15s + 上/下一章 + 睡眠定时倒计时胶囊 | 支持 15 / 30 / 60 分钟 / 本章末 四档定时；倒计时最后 5 秒前台渐弱音量后暂停；允许熄屏连续跨章播放 |

### iOS Safari / PWA 锁屏听书与睡眠定时防挂起技术规范（必读硬约束）
禁止仅用 setTimeout 实现睡眠定时：iOS 锁屏后 JS 定时器会被系统冻结。必须记录绝对截止时间戳 sleepDeadlineMs = Date.now() + minutes * 60000，并在音频元素的 timeupdate、ended、以及 document.visibilitychange 三个回调中同时检查 Date.now() >= sleepDeadlineMs，一旦到达立即 audio.pause() 并保存最终进度。
锁屏跨章不断流预载机制：当前章节播放进度达到 80% 时，前端静默将下一章音频（优先命中 IndexedDB 离线缓存，否则预拉 Blob）预先准备为 nextChapterBlobUrl，在当前章 ended 回调内同步切换 audio.src 并立即调用 audio.play()，最大限度避免 iOS 锁屏态发起新异步请求被系统掐断。
跨设备断点续听提示：打开书时若云端 position_updated_at 晚于本机缓存，自动跳至最新进度并在底部弹出 3 秒 Toast：「已同步至最新进度（第 N 章）· [撤销]」，防止用户误以为进度错乱。
随手精读短文入口：在「备料中心」三大入口卡下方，增设第 4 个轻量快捷通道 「随手精读（粘贴短文）」（POST /api/v1/admin/articles/quick-import），30 秒内将一篇英文文章变成标准短文书包入库，无缝衔接精读、跟读与词库点击统计。
无音频短文 TTS 自动降级与离线容量防爆（v2.1.4 补齐）：
随手精读导入的短文若 audio_seconds == 0，三模式播放器无缝降级浏览器 Web Speech TTS 朗读并显示灰标「短文 · 系统 TTS 朗读」。
IndexedDB v2 → v3 升级严禁清空已下载书包；每次发起离线下载前校验 navigator.storage.estimate()，可用空间 < 200MB 时拦截并引导释放旧书缓存。
