# 聚合门禁, 对标 aidu 的 `npm run check`。一条命令串起本项目全部质量检查,
# 任一项失败则整体非零退出(供人工/未来 CI 调用), 结尾打印每项 PASS/FAIL 摘要。
#
# clippy 的"参数过多/类型复杂"警告(结构性问题, 集中在 jobs.rs 等命令层, 详见
# S2 架构收口计划)当前有 8 处已知存量, 用 $ClippyBaseline 放行存量、禁止新增
# ——警告数超过基线才判失败; 等 S2 拆分 jobs.rs 把这些真正修掉后, 把这个数字
# 调低, 不要调高。
param(
    # R4 (2026-08-11): 实测警告数 7；P0-4 删除旧同步后降到 6，棘轮收紧 7→6。
    # 只降不升; 真清零需把多参数函数改成接收请求结构体 (docs/ROADMAP.md P3), 不要调高绕过。
    [int]$ClippyBaseline = 6
)

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$results = @()

function Run-Check {
    param([string]$Name, [scriptblock]$Action)
    Write-Output ""
    Write-Output "=== $Name ==="
    & $Action
    $ok = ($LASTEXITCODE -eq 0) -or ($null -eq $LASTEXITCODE)
    $script:results += [PSCustomObject]@{ Name = $Name; Pass = $ok }
    if (-not $ok) {
        Write-Output "--- $Name 失败 (exit $LASTEXITCODE) ---"
    }
}

# 1. schema 一致性 (contracts/ <-> prep/aidulc_prep/schemas/)
Run-Check "schema:verify" {
    & "$root\scripts\sync_schema.ps1" -Verify
}

# 1b. 契约基线 (P0-0b): 所有 contracts/*.schema.json 可解析、$id 无重复、$ref 能落到本地 $defs/fixture。
# 不冒充 JSON Schema 校验器; 只保证契约文件本身不坏、引用不断。
Run-Check "contracts:parse" {
    node "$root\scripts\check_contracts.mjs"
}

# 1c. 文档一致性 (2026-12-01): 活跃文档不再互相矛盾 (旧状态/schema 41/断链/模块表缺项)
Run-Check "docs:consistency" {
    node "$root\scripts\check_docs.mjs"
}

# 2. Rust 格式
Run-Check "cargo fmt --check" {
    Push-Location "$root\src-tauri"
    cargo fmt --check
    Pop-Location
}

# 3. Rust clippy (基线放行存量, 禁止新增)
# 实测坑(2026-08-07): `cargo clippy 2>&1 | Out-String` 在 PowerShell 5.1 下对原生程序
# 合并 stdout/stderr 不可靠 —— 同一份未改动代码连续两次门禁跑出 8 和 7 两个不同计数
# (直接用 Bash 跑两次稳定都是 8, 只有走 PS 的 `2>&1` 管道才会漏行)。改用文件重定向
# (交给 cmd.exe 而不是 PowerShell 处理流合并)彻底绕开这个坑, 不是猜一个数字将就。
Run-Check "cargo clippy (baseline<=$ClippyBaseline)" {
    Push-Location "$root\src-tauri"
    $tmpOut = Join-Path $env:TEMP "aidulc_clippy_$PID.txt"
    cmd /c "cargo clippy --release -p aidulc > `"$tmpOut`" 2>&1"
    $output = Get-Content $tmpOut -Raw
    Remove-Item $tmpOut -ErrorAction SilentlyContinue
    Write-Output $output
    # 排除 cargo 自己的摘要行(如 "warning: `aidulc` (bin "aidulc") generated 8 warnings")
    # ——它本身也以 "warning:" 开头, 不排除会把警告数错多算 1。
    $count = ([regex]::Matches($output, '(?m)^warning:(?!.*\bgenerated\b)')).Count
    Pop-Location
    Write-Output "clippy 警告数: $count (基线: $ClippyBaseline)"
    if ($count -gt $ClippyBaseline) {
        Write-Output "超过基线, 说明引入了新警告 —— 请修复新增项, 不要调高 -ClippyBaseline 绕过"
        $global:LASTEXITCODE = 1
    } else {
        $global:LASTEXITCODE = 0
    }
}

# 3b. 单文件规模 (2026-08-31 重构治理方式, 原委详见 scripts/file_size_baseline.json 的 _why)。
# 旧做法是"每个大文件登记一个最大行数, 只能降不能加", 实测失效了: 审计当天 10 个文件同时
# 超出登记值却没人发现 —— 对 registry.rs(每加一条命令就长)/store_mod.rs(每加一条迁移就长)
# 这类结构性增长的文件, 撞线是必然的, 于是门禁常年是红的、大家学会了不看它。
# 现在: 未登记文件一律 defaultMaxFileLines 硬上限(拦的是新长胖的文件, 这条最有价值);
# 登记进 exempt 的不再限行数, 但必须写明"为什么拆了更糟", 且每次都把当前行数打印出来,
# 让增长保持可见而不是悄悄发生。文件内部结构改由 3c 的函数长度门禁把关。
# 范围: src-tauri/src、reader/(排除 node_modules 和前端独立测试文件)。
Run-Check "file-size (未登记文件硬上限; exempt 见 scripts/file_size_baseline.json)" {
    $baselineJson = [System.IO.File]::ReadAllText("$root\scripts\file_size_baseline.json", [System.Text.Encoding]::UTF8)
    $baseline = $baselineJson | ConvertFrom-Json
    $exempt = @{}
    $baseline.exempt.PSObject.Properties | ForEach-Object { $exempt[$_.Name] = $_.Value }
    $defaultMax = $baseline.defaultMaxFileLines
    $violations = @()
    $exemptSizes = @()
    $files = Get-ChildItem "$root\src-tauri\src" -Recurse -Include *.rs
    $files += Get-ChildItem "$root\reader" -Recurse -Include *.js |
        Where-Object { $_.FullName -notmatch '[\\/]node_modules[\\/]' -and $_.FullName -notmatch '[\\/]tests[\\/]' -and $_.Name -notlike '*.test.js' }
    foreach ($f in $files) {
        $rel = $f.FullName.Substring($root.Length + 1) -replace '\\', '/'
        $lines = (Get-Content $f.FullName | Measure-Object -Line).Lines
        if ($exempt.ContainsKey($rel)) {
            $exemptSizes += "  $rel : $lines 行"
            continue
        }
        if ($lines -gt $defaultMax) {
            $violations += "  $rel : $lines 行 (上限 $defaultMax)"
        }
    }
    if ($exemptSizes.Count -gt 0) {
        Write-Output "已登记豁免的文件 (不限行数, 但增长要看得见):"
        $exemptSizes | Sort-Object | ForEach-Object { Write-Output $_ }
    }
    if ($violations.Count -gt 0) {
        Write-Output "超过 $defaultMax 行且未登记豁免:"
        $violations | ForEach-Object { Write-Output $_ }
        Write-Output "—— 先看能不能按真实职责边界拆(参考 docs/archive/GOAL_2026-08-13_FILESIZE.md);"
        Write-Output "确认'长但没混域、拆了更糟'再登记进 scripts/file_size_baseline.json 的 exempt, 并写明理由。"
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "未登记文件全部在 $defaultMax 行内 (共扫描 $($files.Count) 个文件)"
        $global:LASTEXITCODE = 0
    }
}

# 3c. 单函数规模 (2026-08-31 新增)。文件行数是代理指标, 真正让代码难读难改的是**单个函数
# 塞了太多事** —— settings_view.js 当年是一个 render() 塞 5 个 tab, library_view.js 是三个
# 上百行的模态挤在一个类里, 两次都是函数级问题。这条判据直接对着病因, 且只有一个数字
# (超标函数总数), 抄 clippy 基线那一套: 只能降不能加, 不按文件登记豁免名册。
Run-Check "fn-size (单函数上限 + 超标计数只能降)" {
    node "$root\scripts\fn_size_check.mjs"
}

# 4. Rust 产物构建 (R0, 2026-08-07): "门禁全绿"必须蕴含"exe 是最新的"。
# 前端资源在编译期经 generate_context! 嵌入二进制(build.rs 已把 ../reader 递归声明为
# rerun-if-changed), 只跑 clippy/test 产不出 release/aidulc.exe —— 之前就是这个洞让
# "前端改了但用户跑的还是旧界面"成了静默故障。
Run-Check "cargo build --release" {
    Push-Location "$root\src-tauri"
    cargo build --release -p aidulc
    Pop-Location
}

# 4b. 服务端目标编译 (Rev.2 §六-2, 2026-11-29): 此前门禁只编译桌面端,--features server
# 的代码在 Windows 开发机上会静默腐烂 (写坏了要等 Docker 构建才发现)。已实测
# `cargo check --no-default-features --features server --bin aidulc-server` 在本机可编过。
Run-Check "cargo check --features server (aidulc-server)" {
    Push-Location "$root\src-tauri"
    cargo check --no-default-features --features server --bin aidulc-server
    Pop-Location
}

# 4c. 服务端集成测试 (Rev.2 §六-1, 2026-11-29): 用 tower::ServiceExt::oneshot 直接
# 驱动 build_router, 临时数据目录, 不需网络: 作用域矩阵 / 配对码单次使用 / 吊销即 401 /
# push 不许读 / 向导恒 done / 查词未配置 AI 的明确错误。
Run-Check "cargo test --features server (server 集成: 作用域/配对/吊销)" {
    Push-Location "$root\src-tauri"
    cargo test --no-default-features --features server --lib -- --test-threads=1 server::
    Pop-Location
}

# 5. Rust 测试 (必须单线程, 见 memory/pipeline.md: 并行有共享临时 DB 状态冲突)
Run-Check "cargo test --release -- --test-threads=1" {
    Push-Location "$root\src-tauri"
    cargo test --release -p aidulc -- --test-threads=1
    Pop-Location
}

# 5b. 侧车依赖三方一致 (pyproject dependencies / requirements.lock / venv)
# 2026-11-15: pyproject 以前没声明任何运行时依赖, 侧车能否复现取决于本机 venv 碰巧装了什么。
Run-Check "sidecar:deps-lock (pyproject == lock == venv)" {
    $env:PYTHONIOENCODING = "utf-8"
    & "$root\prep\.venv\Scripts\python.exe" "$root\scripts\check_venv_lock.py"
}

# 6. Python 测试
Run-Check "pytest" {
    & "$root\prep\.venv\Scripts\python.exe" -m pytest "$root\prep\tests" -q
}

# 7. 前端测试
Run-Check "vitest" {
    Push-Location "$root\reader"
    npx vitest run
    Pop-Location
}

# 7.5 (S5, 2026-08-08): 阅读器渲染路径冒烟测试 (最小 DOM stub 驱动 AtomicBlock +
# ReaderRenderer, 不引入 jsdom; 覆盖三模式建块/揭示折叠/词级高亮/节奏线/当前句切换)。
Run-Check "node smoke (reader DOM 渲染路径)" {
    Push-Location "$root\reader"
    node tests\_smoke_dom.mjs
    Pop-Location
}

# 7.6 (UX 审计 2026-08-09): 视图层改动冒烟测试 —— 防止已落地的打磨项静默回归。
# 覆盖 prep 移除任务确认三态文案、settings 直达"模型中心"tab、导入卡单对话框、
# 创建译本弹窗三节标题与控件对齐 (A1 回归, 曾误删控件唯一挂载点导致不渲染)。
Run-Check "node smoke (视图层: prep/settings/library)" {
    Push-Location "$root\reader"
    node tests\_smoke_views.mjs
    Pop-Location
}

# 7.6b (M0 契约门禁, 2026-08-12): ui:no-silent-action —— 遍历主要视图全部 button,
# 逐个 click, 断言 300ms 内出现 DOM 变化/toast/modal/路由变化之一。没有任何变化的
# 按钮直接门禁失败 (契约四条 #1: "没有反应本身就是 bug")。例外清单显式写明理由。
Run-Check "node smoke (契约: ui:no-silent-action 全按钮点按有反馈)" {
    Push-Location "$root\reader"
    node tests\_smoke_no_silent.mjs
    Pop-Location
}
# 7.11 (P1-D, 2026-08-10): 旧 AIDU 生词 → .aidu-data v3 转换脚本自检 (interval 天→ms /
# lemma 小写 / _key 丢弃 / 字典透传 的规范不被改坏)
Run-Check "node import_old_aidu --self-test" {
    Push-Location "$root"
    node scripts\import_old_aidu.mjs --self-test
    Pop-Location
}

# 7.12 (F3, 2026-08-11): 验收脚本禁止指向生产端点。cloud/ 已在 P0-5 归档，
# 只扫活跃 scripts/**。
Run-Check "test:no-prod-endpoint(测试/脚本禁真实域名)" {
    $targets = @()
    $targets += Get-ChildItem "$root\scripts" -Recurse -Include "*.mjs","*.js","*.ps1" -File |
        Where-Object { $_.Name -ne "check.ps1" }  # 本门禁定义处提及域名是文档, 不算违规
    $offenders = $targets | Select-String -Pattern 'sync\.viiyd\.com|\.pages\.dev|\.workers\.dev' -CaseSensitive:$false
    if ($offenders) {
        $offenders | ForEach-Object { Write-Output "$($_.Path):$($_.LineNumber): $($_.Line.Trim())" }
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "干净: 测试/脚本无生产域名 (只允许 localhost/127.0.0.1/KV_DIR/example.com)"
        $global:LASTEXITCODE = 0
    }
}

# 8. CSS 令牌纪律: tokens.css 之外的样式文件不得出现裸 #hex 颜色(S3.1, 2026-08-07 清零后
# 立即上强约束, 不设豁免——颜色只能来自 var(--md-sys-color-*))。字号/间距暂不做等价约束:
# 阶梯令牌刚建立, 存量 px/rem 替换是后续工作, 现在加约束会让门禁对着几百处存量代码常年变红。
Run-Check "css:no-raw-hex(tokens.css 之外)" {
    $offenders = Get-ChildItem "$root\reader\styles\*.css" -Exclude "tokens.css" |
        Select-String -Pattern '#[0-9a-fA-F]{3,8}\b'
    if ($offenders) {
        $offenders | ForEach-Object { Write-Output "$($_.Path):$($_.LineNumber): $($_.Line.Trim())" }
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "干净: 除 tokens.css 外无裸 hex 颜色"
        $global:LASTEXITCODE = 0
    }
}

# 8.1 (docs/04 §1.1, 2026-12-01): 8 层 Z-Index 协议 —— 除 tokens.css 外不允许裸数字
# z-index (含 JS 里的 style.zIndex = 数字)。存量 30 处已在本次迁移到 --z-* 令牌,
# 之后新增浮层必须引用令牌; 这一条从"零执行"变成强制门禁。
Run-Check "css:no-raw-z-index(tokens.css 之外)" {
    $offenders = @()
    $offenders += Get-ChildItem "$root\reader\styles\*.css" -Exclude "tokens.css" |
        Select-String -Pattern 'z-index\s*:\s*-?\d'
    $offenders += Get-ChildItem "$root\reader" -Recurse -Include *.js |
        Where-Object { $_.FullName -notmatch '[\\/]node_modules[\\/]' } |
        Select-String -Pattern "zIndex\s*=\s*['""]?-?\d|z-index\s*:\s*-?\d"
    if ($offenders) {
        $offenders | ForEach-Object { Write-Output "$($_.Path):$($_.LineNumber): $($_.Line.Trim())" }
        Write-Output "违反: 浮层层级必须引用 tokens.css 的 --z-* 令牌"
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "干净: 除 tokens.css 外无裸数字 z-index"
        $global:LASTEXITCODE = 0
    }
}

# 8.4 (完整设计交付确认 §10 item 11): .atomic-block(JS 里的 .blk 别名)及其子元素禁止
# backdrop-filter 与 background-image —— 3000+ span 的章节里逐块纹理/滤镜重绘代价成倍上升。
# 纸纹只能是 body::before 单一实例(tokens 里的 --rd-grain-*)。reader.css 顶栏的
# backdrop-filter 在 .rd-top 上, 不是 atomic-block, 不受影响。
Run-Check "css:no-blk-texture(.atomic-block 禁 backdrop-filter/background-image)" {
    $offenders = Get-ChildItem "$root\reader\styles\*.css" |
        Select-String -Pattern '\.atomic-block[^{]*\{[\s\S]*?(backdrop-filter|background-image)'
    if ($offenders) {
        Write-Output "违反: .atomic-block 上使用了 backdrop-filter 或 background-image"
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "干净: .atomic-block 未使用滤镜/纹理"
        $global:LASTEXITCODE = 0
    }
}

# 8.4b (S6b, 2026-08-10): 虚线规则 —— 设计 §07 "1.5px dashed + 40% 纸面填充是全系统唯一
# 允许的虚线"。规则针对的是**边框/轮廓** (border/outline); 2026-12-01 2.1 的生词轻标用的是
# `text-decoration: underline dashed` (docs/03 §6 的琥珀虚线), 那不是容器虚线, 不在此列 ——
# 因此扫描条件收窄到"同一规则块里 border/outline 与 dashed 共存", 文字下划线不再被误伤。
Run-Check "css:dashed-rule(边框虚线=1.5px+40%填充, 仅空态)" {
    $cssFiles = Get-ChildItem "$root\reader\styles\*.css"
    $viol = @()
    foreach ($f in $cssFiles) {
        $content = Get-Content -Raw -Encoding UTF8 $f.FullName
        # 只找"边框/轮廓虚线"的规则块 (正文下划线虚线不算)
        foreach ($m in [regex]::Matches($content, '([^{}]+)\{([^{}]*(?:border|outline)[^{}]*dashed[^{}]*)\}')) {
            $sel = $m.Groups[1].Value.Trim()
            $body = $m.Groups[2].Value
            $dash = [regex]::Match($body, 'dashed')
            # 1.5px dashed
            if ($dash.Success -and $body -notmatch '1\.5px\s+dashed') {
                $viol += "$($f.Name): $sel 虚线不是 1.5px dashed"
            }
            # 40% 纸面填充 (color-mix surface 40%)
            if ($dash.Success -and $body -notmatch '40%\s*,?\s*transparent' -and $body -notmatch 'rgba\([^)]*\.4') {
                $viol += "$($f.Name): $sel 虚线缺 40% 纸面填充"
            }
            # 只允许空态类
            if ($dash.Success -and $sel -notmatch 'book-empty|dropzone|empty|import') {
                $viol += "$($f.Name): $sel 虚线出现在非空态类"
            }
        }
    }
    if ($viol.Count) {
        $viol | ForEach-Object { Write-Output "违反: $_" }
        $global:LASTEXITCODE = 1
    } else {
        Write-Output "干净: 全部虚线 = 1.5px + 40% 填充, 且仅空态"
        $global:LASTEXITCODE = 0
    }
}

# 8.5 (M7 Round 6, 2026-08-08): 令牌对比度门禁 —— 直接解析 tokens.css 计算每个
# palette × mode 的关键前景/背景对, WCAG AA 正文 ≥ 4.5 不达标即失败。
# 防"以后改了某个令牌把无障碍做坏"静默发生。
Run-Check "contrast (WCAG AA >= 4.5, 解析 tokens.css)" {
    Push-Location "$root"
    node scripts\check_contrast.mjs
    Pop-Location
}

Write-Output ""
Write-Output "=================================="
Write-Output "汇总"
Write-Output "=================================="
$allPass = $true
foreach ($r in $results) {
    $mark = if ($r.Pass) { "PASS" } else { "FAIL"; $allPass = $false }
    Write-Output ("{0,-40} {1}" -f $r.Name, $mark)
}
Write-Output "=================================="

if ($allPass) {
    Write-Output "全部通过"
    exit 0
} else {
    Write-Output "存在失败项, 见上方明细"
    exit 1
}
