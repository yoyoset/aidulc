# 390×844 移动端基线 (P3-1)

- 生成: 2026-12-01T12:55:50.592Z
- 浏览器: Chrome/158.0.8127.88
- fixture: scripts/p3_fixture_books.json
- headless: 安全区为 0, 真机 safe-area 需 Android/iOS 设备复核

| 视口 | 路由 | 挂载 | 横向溢出 | <44px 触控目标 | 底栏 |
|---|---|---|---|---|---|
| 390x844 | bookshelf | ✓ | 0px | 0 | 56px |
| 390x844 | study | ✓ | 0px | 0 | 56px |
| 390x844 | me | ✓ | 0px | 0 | 56px |
| 375x812 | bookshelf | ✓ | 0px | 0 | 56px |
| 375x812 | study | ✓ | 0px | 0 | 56px |
| 375x812 | me | ✓ | 0px | 0 | 56px |
| 844x390 | bookshelf | ✓ | 0px | 0 | — |
| 844x390 | study | ✓ | 0px | 0 | — |
| 844x390 | me | ✓ | 0px | 0 | — |
| 768x1024 | bookshelf | ✓ | 0px | 0 | — |
| 768x1024 | study | ✓ | 0px | 0 | — |
| 768x1024 | me | ✓ | 0px | 0 | — |
| 760x900 | bookshelf | ✓ | 0px | 0 | — |
| 760x900 | study | ✓ | 0px | 0 | — |
| 760x900 | me | ✓ | 0px | 0 | — |
| 767x900 | bookshelf | ✓ | 0px | 0 | — |
| 767x900 | study | ✓ | 0px | 0 | — |
| 767x900 | me | ✓ | 0px | 0 | — |
| 800x900 | bookshelf | ✓ | 0px | 0 | — |
| 800x900 | study | ✓ | 0px | 0 | — |
| 800x900 | me | ✓ | 0px | 0 | — |
| 1024x768 | bookshelf | ✓ | 0px | 0 | — |
| 1024x768 | study | ✓ | 0px | 0 | — |
| 1024x768 | me | ✓ | 0px | 0 | — |

## 阻断项

- 无

## 管理台 390×844

- books: ✓ · 溢出 0px · <44px 0
- users: ✓ · 溢出 0px · <44px 0
- keys: ✓ · 溢出 0px · <44px 0
- sync: ✓ · 溢出 0px · <44px 0

## 登录页 390×844

- 挂载: ✓
- 横向溢出: 0px
- <44px 触控目标: 0
- 截图: `login-390x844.png`

## 阅读器 390×844

- 横向溢出: 0px
- <44px 触控目标: 3
- 底部工具条: 可见 52px
- 截图: `reader-390x844.png`

## 离线下载 (真实 IndexedDB)

- manifest 状态: ready
- 字节: 4 · 失败文件: 0
- 书架缓存记录: [["b1","ready"]]
- bookpack 章节重组: 1 · 音频落库: 是
- 命名空间 uid: u-reader

## 阅读器返回后 body 浮层残留

- 无
