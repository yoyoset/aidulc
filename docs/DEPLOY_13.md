# 13 部署手册（2.0，2026-12-01）

> **最近一次部署（2026-12-01）**：schema `v42`；备份 `/opt/aidulc/data.bak-20261201-0135`；
> 旧镜像 `aidulc:pre-v2`；`/api/health` 返回 42；Pixel 6 真机确认新书架/我的/阅读器。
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

# 4) 校验：健康 + schema 版本（当前应为 42）
curl -fsS http://10.1.1.13:8115/api/health
```

## 回滚

```bash
ssh root@10.1.1.13 'docker tag aidulc:pre-v2 aidulc:local && cd /opt/aidulc-app && docker compose up -d --force-recreate'
# 若 schema 已升级到 42 而回滚到 41 的二进制：旧二进制会忽略新列（只读不需要），
# 但强烈建议同时恢复备份的数据目录：
ssh root@10.1.1.13 'cd /opt/aidulc-app && docker compose stop aidulc \
  && rm -rf /opt/aidulc/data && cp -a /opt/aidulc/data.bak-<时间> /opt/aidulc/data \
  && docker compose up -d'
```

## 注意

- `docker-compose.yml` 在 13 上维护（卷路径是本机事实），不要用仓库里的版本覆盖。
- GitHub/Crates 可达；`rust:bookworm` 基础镜像未缓存，首次构建需要拉取（约数分钟）。
- 前端是宿主挂载：只改 `reader/` 时同步文件即可，刷新浏览器生效，不需要重建镜像。
- 13 上没有 `sqlite3` 命令；备份靠"停容器 + 复制数据目录（db + wal + shm 一起）"。
