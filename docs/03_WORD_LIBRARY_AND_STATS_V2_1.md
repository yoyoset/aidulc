<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 纯词库设计、阅读点击排序公式与频次统计规范
版本：v2.1.4（2026-12-01 · 终版定稿） 核心原则：没有歌单，就是词库。 严格遵守单一功能原则，不让用户费心去建歌单、分文件夹、维护分类。用户在阅读中点过的词、查过的词、听过的词自动沉淀到词库，背单词的顺序直接由「当前在读哪本书 + 阅读点击频次与近因」自动排好。
## 一、核心业务闭环（阅读点击 → 自动排序 → 直接背词）
flowchart LR
A["正在读某本书 (#/reader/:bookId)<br/>点击查词 / 点喇叭听发音 / 跟读"] -->|"自动写入 word_events (防抖+幂等)"| B["词库事件账本 (word_events)<br/>同步递增 vocab.click_count / last_clicked_at"]
B -->|"自动计算 priority_score"| C["词库 (#/words)<br/>默认按「当前阅读点击优先」自动置顶"]
C -->|"一键点击「开始背词」"| D["背词执行器 (翻卡自测 / 听词连播)<br/>评分结果再回写 SRS 与 word_events"]

## 二、背单词排序核心公式（小模型必须严格按此实现，零自由发挥）
### 2.1 「当前在读书（current_book_key）」的确定性取值
查询当前用户的 reading_state 表，取 ORDER BY last_opened_at DESC LIMIT 1 对应的 book_key 作为 current_book_key。
若用户从未打开过任何书，则 current_book_key = ""，所有词的 in_current_book = 0。
前端若显式传入 Query 参数 book_key=<指定书>，则以该书作为上下文计算 in_current_book。
### 2.2 默认排序：sort=reading_priority（当前阅读点击优先）
每个词计算一个确定性整数分数 priority_score（全部使用整数运算，前后端完全一致，无浮点误差）：
in_current_book  = 1  if (word.source_book_key == current_book_key
OR 最近 7 天在 current_book_key 中有 >=1 次 word_events)
else 0
recent_clicks_7d = COUNT(word_events)
WHERE user_id = :uid AND lang = :lang AND lemma = word.lemma
AND event_type IN ('lookup', 'audio_play', 'shadow_read', 'review_again')
AND created_at >= (now_ms - 7 * 86400 * 1000)
is_due           = 1  if (word.srs_stage == 'new' OR word.next_review <= now_ms)
else 0
priority_score   = (in_current_book * 1000)
+ (min(recent_clicks_7d, 50) * 100)
+ (min(word.click_count, 500) * 10)
+ (is_due * 50)

平局决胜顺序（Tie-Breaker，严格按顺序）：
priority_score DESC
last_clicked_at DESC（刚刚点过的排最前）
created_at DESC（新加入的排前面）
lemma ASC（字母序兜底，保证分页稳定不抖动）
为什么这个公式好用：
你刚刚在当前读的书里点查了 2 次的词：1000 + 200 + 20 + 50 = 1270 分，稳居最前面。
以前别的书里累计点过 15 次但最近没看的词：0 + 0 + 150 + 50 = 200 分，自动排在当前在读书词后面。
你切去读一本新书后，打开词库，不用手动切任何歌单或分组，新书里刚点过的词自动浮到顶部等你背。
### 2.3 词库提供的 4 种排序与 4 种快捷筛选

| 参数 | 枚举值 | 中文标签 | 排序 / 筛选规则 |
|---|---|---|---|
| sort | reading_priority（默认） | 当前阅读优先 | 按上述 priority_score DESC + Tie-Breaker |
| sort | click_desc | 点击最多 | click_count DESC, last_clicked_at DESC, lemma ASC |
| sort | added_desc | 最近加入 | added_day DESC, created_at DESC, lemma ASC（列表按天自然分组显示「今天 / 昨天 / 11月28日」） |
| sort | due_asc | 到期复习 | 仅展示或优先展示 next_review <= now，按 next_review ASC |
| filter | all（默认） | 全部 | 当前语种全量词库 |
| filter | current_book | 当前在读书 | 仅 in_current_book == 1 |
| filter | today | 今日新加 | added_day == today_yyyymmdd |
| filter | stubborn | 高频顽固词 | click_count >= 3 AND (srs_stage IN ('new','learning') OR ease_factor < 2.0) |

## 三、事件采集、防抖、幂等与自动晋升规则
### 3.1 事件类型与物化计数规则

| event_type | 触发点 | vocab.click_count | vocab.play_count | vocab.last_clicked_at |
|---|---|---|---|---|
| lookup | 阅读器点词查释义 / 词库点开详情 | +1 | 不变 | 更新为 created_at |
| audio_play | 点发音喇叭 / 听词连播播到该词 | 不变 | +1 | 更新为 created_at |
| shadow_read | 跟读模式触发 | 不变 | +1 | 更新为 created_at |
| manual_add | 手动点「加入词库」 | 不变 | 不变 | 更新为 created_at |
| review_again | 背词翻卡选「忘了」 | +1 | 不变 | 更新为 created_at |
| review_hard / good / easy | 背词翻卡选「困难 / 记得 / 简单」 | 不变 | 不变 | 更新为 created_at |

### 3.2 关键防呆边界
10 秒前端防抖：同一设备对同一 (lang, lemma, event_type) 在 10,000ms 内重复触发，只生成 1 条 word_events，防止误触连点污染频次。
服务端事务幂等：INSERT OR IGNORE INTO word_events (...)；仅当 rows_affected == 1 时，才在同一事务内更新 vocab 的 click_count / play_count / last_clicked_at。
未入库词自动晋升提示（3 次阈值）：阅读器查了一个尚未加入 vocab 的词时，依然记录 word_events(event_type='lookup')；当服务端发现该词最近 14 天内 lookup 次数 >= 3，在 POST /api/v1/word-events 返回 nudge_promote，查词浮层顶部提示「你已查过该词 N 次 · 一键加入词库」；加入时自动回溯历史 word_events 回填 click_count。
删书不丢词、不丢统计：vocab 与 word_events 与 editions 无外键级联删除；原书删除后，词条仍保留 source_book_title 与 example_sentence 快照。
## 四、频次统计口径（GET /api/v1/word-stats/overview）
词库页顶部提供一个可折叠的紧凑统计条（默认展开 4 个数字卡，点击「展开统计详情」看趋势与榜单，不抢占词表主屏）：
四联数字卡：词库总数 · 今日新加 · 今日点击 · 待复习数（点击卡片直接切换对应 filter）。
每日活跃趋势（daily_series）：按 day 聚合近 7 天 / 30 天的 added / clicks / plays / reviews。
点击频次 Top 20（top_clicked）：按选定窗口内 lookup 次数降序，直观看到最常卡壳的词。
按书生词分布（by_book）：按 source_book_key 聚合每本书产生的词数与点击数，点击某本书即把词库筛选到该书。
## 五、背词执行器（直接消费当前排序列表，零歌单概念）
用户在词库页看到当前筛选+排序后的单词列表后，顶栏只有一个主动作按钮：「开始背词（N 词）」，进入全屏背词执行器（word_runner_view.js），支持两种模式一键切换：
翻卡自测模式（默认）：
正面显示：单词 + 音标 + 发音按钮 + 点击频次徽标（如 已点 5 次 · 当前在读）+ 原书例句（可选隐藏）。
点击卡片任意区域或按 Space 翻面显示中文释义；底部四档大按钮（忘了 / 困难 / 记得 / 简单，最小高度 48px）。
评分后立即本地更新 IndexedDB + 写入 Outbox（vocab + word_events(review_*)），离线 100% 可用。
听词连播模式（磨耳朵）：
直接按当前词库排序顺序连续播报：英文发音（1x/2x）→ 停顿 1.5s 跟读 → 可选播报简明释义 → 下一词。
复用 P1 的锁屏 MediaSession（上一词/下一词/暂停）与 15 / 30 / 60 分钟 睡眠定时，每播完一词静默记一条 word_events(audio_play)。
## 六、v2.1.2 英语学习闭环补足（词形归并 · 熟词僻义 · 生词反哺 · 语料自测）
词形还原（Lemma）归并与熟词僻义多语境回溯：
在书中点查 ran、running、runs 时，后端词典统一归并到词元 run 入库，避免词库碎片化；同时在 word_events 中保存 surface_form（原文词形）与 context_sentence（完整原句）。
点开词库详情抽屉时调用 GET /api/v1/words/:lang/:lemma/occurrences，展示该词在不同书籍/章节里最近 5 处真实原句，自然攻克“熟词僻义”（如 address 在不同语境下分别意为“地址 / 演讲 / 解决”），点击任意原句直接跳回原书对应章节。
阅读器生词轻标反哺（词库 → 阅读正向循环）：
阅读器正文可选开启「生词轻标」（默认开启，设置中可一键关）：基于本地 IndexedDB vocab 镜像做 O(1) 词表匹配，零网络开销。
处于 new / learning 阶段的词在正文中呈现极淡的琥珀色虚线下划线（不打断阅读心流），点击即直接弹出释义卡并记 lookup 频次；一旦该词在背词中达到 mastered，下划线自动消失，提供直观的进步正反馈。
语料 · 金句 · 语法遮盖回译自测闭环（#/words?tab=notes）：
在 #/words 顶栏通过 词库 | 语料·金句·语法 切页进入，按 全部 | 短语俚语 | 金句表达 | 语法用法 | 随笔 筛选。
点击「开始遮盖自测」进入全屏主动回忆模式：先仅展示中文译文 + 将核心短语/句型挖空的英文原句（如 She decided to _____ _____ and face her fears.），用户脑中回忆或口头造句后点击翻开核对原文与 AI 语法精析，底部二选一「再练一次 / 已掌握」，真正把读过的金句与语法转化为自己的输出能力。
每日学习闭环反馈：
词库与「我的」页面联合展示今日学习总览：精读时长、跟读时长、听书时长、今日新增/复习词数 与 连续学习天数（streak_days）。
离线词形对齐与 30 天同步窗口（v2.1.4 补齐）：
离线点词未命中本地词典缓存时暂传 surface_form.toLowerCase()；连网回传至服务端 sync_v2_service 时统一做 Lemma 归一化（如 running -> run）再写 word_events 并更新 vocab.click_count，避免离线/在线点击分裂。
/api/v1/sync 仅向客户端下发最近 30 天 word_events，保障新设备冷启动毫秒级完成。
