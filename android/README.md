# aidulc Android 薄客户端（WebView APK）

这是“一台主库 + 薄客户端”的 Android 外壳：APK 只包含 WebView，启动后加载主库的
`reader/`，账户、书库、生词、笔记、同步全部仍在 13 的主库。它不把 SQLite/备料/模型
塞进 APK，也不改 `/api/v1` 的 same-origin 假设。

## 构建

需要：

- JDK 17（`JAVA_HOME`）
- Android SDK：`platforms;android-35`、`build-tools;35.0.0`、`platform-tools`
- `android/local.properties` 指向 SDK（不提交）

```powershell
$env:JAVA_HOME='C:\Users\yoyos\Android\jdk17\jdk-17.0.21.1+2'
$env:ANDROID_HOME='C:\Users\yoyos\Android\Sdk'
cd android
.\gradlew.bat assembleRelease
```

默认主库地址是 `http://10.1.1.13:8115`；换地址：

```powershell
.\gradlew.bat assembleRelease -PaidulcServerUrl=http://10.1.1.13:8115
```

产物：

- `android/app/build/outputs/apk/release/app-release.apk`
- `android/app/build/outputs/apk/debug/app-debug.apk`（debug 包名 `com.aidulc.thin.debug`，可与 release 共存）

## 签名

`android/keystore.properties`（不提交）存在时，release 用项目密钥签名；不存在时退回
debug 签名，保证 clone 后可构建。正式分发的 keystore 放在仓库外，并备份好——换 key
后已安装用户必须卸载重装，不能覆盖升级。

## 服务器地址

首次启动会弹出地址输入框，默认填 `BuildConfig.AIDULC_SERVER_URL`。连不上时弹窗可
重试或修改地址。WebView 允许内网明文 HTTP（`network_security_config.xml` 的
`cleartextTrafficPermitted`），因为主库就是 Tailscale/内网 `http://`。

## 能力边界

- 账户登录、书架、阅读器、学习、IndexedDB 离线镜像由 Web 端提供。
- 文件选择（上传 `.zip`）通过 `WebChromeClient` 接通；下载走系统 `DownloadManager`。
- WebView 不保证熄屏后台音频；听书/睡眠定时的真机限制仍按 P1 矩阵记录。
- 不做原生推送、后台同步服务；App 不在前台时同步由 Web 端下次打开恢复。
