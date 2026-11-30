# contracts/：跨端契约的唯一来源

`contracts/*.schema.json` 是 Rust / Python / 前端共享的契约来源。`prep/aidulc_prep/schemas/` 是侧车打包拷贝，不是第二份权威；改 `bookpack.schema.json`、`job_request.schema.json`、`progress.schema.json` 后必须跑：

```powershell
.\scripts\sync_schema.ps1
.\scripts\sync_schema.ps1 -Verify
```

## 约定

- **版本**：`/api/v1` 只增不破坏；破坏性变更开 `/api/v2`。`$id` 保持稳定。
- **成功**：`{ ok: true, data: ... }`。
- **失败**：`{ ok: false, error: { code, message, detail? } }`。
- **身份**：只来自会话（Cookie/Bearer）；请求体里的 `user_id` 一律不可信，服务端忽略。
- **逐项结果**：批量接口返回 `results: [{ client_id, status, code?, message? }]`；`status` 为 `accepted/rejected/retry`。
- **分页**：返回 `next_since`、`has_more`，多实体同步可加 `entity_cursors`；只有该实体页完整时才推进该实体 cursor。
- **幂等**：`client_id` / `session_id` / `operation_id` 重复重放不产生第二次副作用。
- **事件**：SSE `library-changed` payload 只增不改；客户端必须幂等。
- **权限**：隐藏资源统一 404；管理员 bypass 必须显式，不靠客户端隐藏。

## 文件

| 文件 | 用途 |
|---|---|
| `api_v1.schema.json` | `/api/v1` 错误、推书结果、书目列表 |
| `api_v2_sync.schema.json` | catalog、bundle、`/api/v1/sync` 请求/响应 |
| `api_v2_library.schema.json` | 管理台批量标签、存储、删除结果 |
| `bookpack.schema.json` | 书包格式 |
| `job_request.schema.json` | 备料请求 |
| `progress.schema.json` | 进度事件 |

`fixtures/` 放最小 golden 样例，只用于契约形状测试，不放真实用户数据。
