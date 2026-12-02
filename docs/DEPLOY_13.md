# 13 部署手册（2.1 · schema v43，2026-12-01）

> **最近一次已上线版本（2026-12-02）**：服务端 `2.1.4` · schema `v43`；前端 `reader/`（`?v=20261202b`：重绘 `icon.svg`、统一矢量图标库 `icons.js`、章节与句子悬停/手机触控落点反馈）已原地热同步至 `10.1.1.13:/opt/aidulc-app/reader`；容器 `aidulc` 未重建；备份 `/opt/aidulc/data.bak-20261201-1519`；
> 回滚镜像 `aidulc:pre-v2.1`；`/api/health` 返回 `schema_version: 43, version: "2.1.4"`；Pixel 6 真机更新 `aidulc-android-2.1.5.apk`（`versionCode=3`）。
> 13 上的 `docker-compose.yml` 以本机为准，不要用仓库版本覆盖。

主库：`10.1.1.13`，容器 `aidulc`，端口 `8115 -> 8080`。数据 `/opt/aidulc/data`，
书库 `/mnt/14t/aidulc/books`，前端静态目录 `/opt/aidulc-app/reader`（宿主挂载，改前端不必重建镜像）。

## 发布步骤（已验证）

```bash
# 1) 本地：把源码送到 13（rsync 本机没有；用 tar over ssh，排除构建产物）
cd /f/my_ai/aidulc
tar -czf - --exclude=target --exclude=node_modules --exclude=dist --exclude=android \
  src-tauri reader Dockerfile | ssh root@10.1.1.13 \
  'rm -rf /opt/aidulc-app/src-tauri/src /opt/aidulc-app/reader && tar --no-same-owner -xzf - -C /opt/aidulc-app'

# 2) 13：保留旧镜像以便回滚，然后重建（容器继续跑旧版）
ssh root@10.1.1.13 'docker tag aidulc:local aidulc:pre-v2 || true'
ssh root@10.1.1.13 'cd /opt/aidulc-app && docker compose build'

# 3) 停机 → 备份数据目录（含 WAL）→ 起新版
ssh root@10.1.1.13 'cd /opt/aidulc-app && docker compose stop aidulc \
  && cp -a /opt/aidulc/data /opt/aidulc/data.bak-$(date +%Y%m%d-%H%M) \
  && docker compose up -d'

# 4) 校验：健康 + schema 版本（2.0 为 42，2.1 起应为 43）
curl -fsS http://10.1.1.13:8115/api/health
```

## v43 发布检查单（2.1，未执行）

```bash
# 0) 本地先全绿（迁移幂等 + 词库/同步/备料测试）
cd /f/my_ai/aidulc && ./scripts/check.ps1

# 1) 推送源码（同上方步骤 1）
# 2) 保留回滚点：旧镜像 + 停机备份 (db + wal + shm)
ssh root@10.1.1.13 'docker tag aidulc:local aidulc:pre-v2.1 \
  && cd /opt/aidulc-app && docker compose stop aidulc \
  && cp -a /opt/aidulc/data /opt/aidulc/data.bak-$(date +%Y%m%d-%H%M)'

# 3) 重建并启动
ssh root@10.1.1.13 'cd /opt/aidulc-app && docker compose build && docker compose up -d'

# 4) 健康检查必须返回 schema_version: 43
curl -fsS http://10.1.1.13:8115/api/health

# 5) 冒烟：登录 → 打开一本书点 2 个词 → #/words 默认排序第一是刚点的词
#    → 备料中心概览能列出节点/流水 → 手机/iPad 各过一遍 (docs/04 四档视口)
```

回滚 v43 → v42：`docker tag aidulc:pre-v2.1 aidulc:local` 后重建, 并恢复上面的
`data.bak-<时间>` 目录。**只回滚二进制不恢复数据也可行**(v43 是纯加列/加表, 旧二进制
忽略新列/新表), 但新表里的点击事件会在回滚窗口内停止累积, 恢复备份才是一致状态。

## 回滚

```bash
ssh root@10.1.1.13 'docker tag aidulc:pre-v2 aidulc:local && cd /opt/aidulc-app && docker compose up -d --force-recreate'
# 若 schema 已升级到 43 而回滚到 42 的二进制：旧二进制会忽略新列/新表 (读路径不需要),
# 但强烈建议同时恢复备份的数据目录 (点击事件账本只在 v43 里继续累积):
ssh root@10.1.1.13 'cd /opt/aidulc-app && docker compose stop aidulc \
  && rm -rf /opt/aidulc/data && cp -a /opt/aidulc/data.bak-<时间> /opt/aidulc/data \
  && docker compose up -d'
```

## 注意

- `docker-compose.yml` 在 13 上维护（卷路径是本机事实），不要用仓库里的版本覆盖。
- GitHub/Crates 可达；`rust:bookworm` 基础镜像未缓存，首次构建需要拉取（约数分钟）。
- 前端是宿主挂载：只改 `reader/` 时同步文件即可，刷新浏览器生效，不需要重建镜像。**注意**：切勿在容器运行时 `rm -rf /opt/aidulc-app/reader` 整个根目录（会导致 Docker bind-mount 原 inode 失效、页面返回 404）；应原地覆盖解包，或同步后执行 `docker compose up -d --force-recreate aidulc`。
- 13 上没有 `sqlite3` 命令；备份靠"停容器 + 复制数据目录（db + wal + shm 一起）"。
