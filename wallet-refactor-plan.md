# Polygon Wallet 重构任务规划（并发版）

- 状态：可执行，待开工
- 基线：2026-12-07 工作区 HEAD；开工时在 T0 重新量取，不认文档里的数字
- 取代：`8e7a9ee` 的旧版 `wallet-refactor-plan.md`（旧版仍可从 git 历史取回）
- 最高原则：**零行为变更**。只搬代码，不改 `.key` / `.test_id` / `.role` / `.label` / 文案 / 存储格式 / SQL / 视觉 / 场景名
- 范围：只拆 `lib.rs`、`app.rs`、`ui/mod.rs`、`ui/home.rs` 四个热点。**不做** `domain/` 目录、独立 crate、多 `State`、async runtime、UI 重设计

---

## 0. 一页摘要

只做三组事情：

1. **Lane A**：`lib.rs`（3,523 行）→ `scenes/` + `tests/` + `testkit.rs`，只留组合根。
2. **Lane B**：`app.rs`（3,336 行）→ 先拆 `tick`（365 行）到 `app/tick.rs`，再按功能拆 `app/<feature>.rs`。
3. **Lane C**：`ui/mod.rs`（1,097 行）→ `ui/kit/` + `ui/chrome.rs`；`ui/home.rs`（1,372 行）→ `ui/home/*.rs`。

三组写入的文件互不重叠，所以 **A / B / C 可以三条泳道并行**；每条泳道内部严格串行。
跨泳道只有一个约束：**旧路径必须继续能解析**（见 §3.3 路径契约）。

---

## 1. 基线（2026-12-07 实测，仅作批次大小参考）

单 crate，42 个 `.rs`，共 **19,204 行**；**173 个 `#[test]` 标注**（Windows 上实际收集 172：171 passed + 1 ignored；其中一条 Linux-only 测试不参与编译）；**63 个场景**。

| 文件 | 总行 | 生产 / 测试 | 内容 | 60 天内被改动 |
|---|---:|---:|---|---:|
| `src/lib.rs` | 3,523 | 702 / 2,821 | 组合根 + 63 个场景 + 82 个测试 | 38 次 |
| `src/app.rs` | 3,336 | 3,135 / 201 | 1 个 `impl State`、138 个方法、`tick` 365 行 | 20 次 |
| `src/ui/home.rs` | 1,372 | 1,349 / 23 | 6 个屏 + 10 个 helper | 20 次 |
| `src/ui/mod.rs` | 1,097 | 1,097 / 0 | 设计令牌 + chrome + 控件 + 弹层 | 17 次 |
| `src/chain.rs` | 1,056 | 797 / 259 | JSON-RPC + Blockscout + FakeChain | — |
| `src/model.rs` | 836 | 589 / 247 | 纯领域 | 14 次 |
| `src/remote.rs` | 693 | 530 / 163 | D1 HTTP + SQL + 行映射 | — |
| `src/keys.rs` | 657 | 382 / 275 | 信封 + 钱包行 | — |

- `app.rs`：`State` 41 个字段（其中约 15 个已经是子结构）、138 个方法、`Default` 257 行、`tick` 365 行。
- 前 4 个文件占 49%，前 8 个占 65%。
- 最近 60 天 76 个提交：`lib.rs` 出现在 38 个提交里，`ui/home.rs` 20 个，`app.rs` 20 个，`ui/mod.rs` 17 个。
- 结论：这是“功能面广导致的体量集中”，不是依赖纠缠；拆分是组织问题，不是架构重写。

> 更正：早前把 `tick` 估成 533 行，是按“下一个缩进 4 的方法”计算的，把后面的自由函数 `run_send` 等算进去了；`tick` 本体是 **365 行**（`src/app.rs:2610-2974`）。

---

## 2. 目标形态

```
src/
  lib.rs                 组合根：mod 声明、poll、start、SCENES 注册（≤ 200 行）
  view.rs                唯一 view（不动）
  theme.rs               设计令牌（不动）
  scenes/                mod.rs + list/lock/setup/create/home/send/backup/settings/locales.rs
  tests/                 mod.rs + testkit.rs + 按功能分文件（cfg(test)）
  app.rs                 模块根：Screen/Menu/State/Default/通用访问器/再导出（≤ 600 行）
  app/                   tick.rs + lock/setup/list/create/home/send/scan/backup/password/settings/wallets/persist/sync.rs
  ui/
    mod.rs               再导出层：mod kit; mod chrome; pub use（≤ 150 行）
    kit/                 typography/controls/layout/chips/qr/feedback/overlay
    chrome.rs            titlebar/header/bottom_menu/screen/frame/swipe_back/gate_screen
    home.rs              home 屏的模块根（≤ 80 行）
    home/                balance/receive/activity/detail/send.rs
    list.rs lock.rs setup.rs create.rs backup.rs settings.rs password.rs guide.rs scan.rs icons.rs（不动）
```

预算（软上限，超出要写理由）：

| 文件 | 预算 |
|---|---:|
| `lib.rs` | 200 |
| `app.rs` | 600（`Default` 257 行是地板） |
| `app/tick.rs` | 250 |
| `app/<feature>.rs` | 450 |
| `ui/mod.rs` | 150 |
| `ui/home.rs` | 80 |
| `ui/home/*.rs` | 350 |
| `ui/kit/*.rs` / `ui/chrome.rs` | 400 |
| `scenes/*.rs` | 250 |
| `src/tests/*.rs` | 600 |

---

## 3. 并发规则（本文重点）

### 3.1 三条硬规则

1. **文件级冲突**：两个任务只要写同一个文件，就不能并发。Rust 的模块拆分也一样——`mod` 声明和 `pub use` 都在同一个根文件里，合并时一定冲突。
2. **共享根文件是串行点**：`src/lib.rs`、`src/app.rs`、`src/ui/mod.rs`、`src/ui/home.rs` 各自只能有一个写者。
3. **跨泳道靠路径契约解耦**：只搬实现，旧路径继续可解析；否则 A/B/C 虽然文件不重叠，也会因为 import 路径变化而互相编译失败。

### 3.2 并发矩阵

| 任务对 | 能并发？ | 原因 |
|---|---|---|
| T1 + T2 | ❌ | 都写 `src/lib.rs`（即使一个是场景、一个是测试，`mod` 声明在同一文件） |
| T3 + T4 | ❌ | 都写 `src/app.rs` / `src/app/**` |
| T1 + T3/T4 | ❌ | T1 的“场景时钟固定”改 `src/app.rs` 的 `tick` 一行；T1 合并后 A 与 B 才完全解耦 |
| T5 + T6 | ✅ | `ui/mod.rs` vs `ui/home.rs` 不相交；前提是 T5 保留 `ui::*`、T6 保留 `ui/home.rs` 作为模块根 |
| Lane A（T1/T2）+ Lane B（T3/T4） | ✅ | `lib.rs`/`scenes`/`tests` vs `app.rs`/`app` 文件不相交 |
| Lane A + Lane C（T5/T6） | ✅ | 同上 |
| Lane B + Lane C | ✅ | 同上 |
| T7（边界测试） + 任意 | ✅ | 只新增 `tests/arch.rs`，不碰生产文件 |
| T8（文档 + `rune.toml`） + 任意 | ⚠️ | 文件不冲突，但它描述的是完成后的形态；**最后做** |
| T9（收尾） + 任意 | ❌ | 只能在所有泳道合并后 |
| T0（基线） + 任意 | ❌ | 基线必须先固定 |

> 一句话：**A、B、C 三条泳道可以并行；每条泳道内部串行；T0 和 T9 是全局串行点。**

### 3.3 路径契约（并行的前提）

| 泳道 | 必须保持不变 | 谁在消费 |
|---|---|---|
| A（T1/T2） | `crate::scenes::SCENES` 对测试可见；场景名与顺序不变 | `lib.rs::start`、`tests/scenes.rs` |
| B（T3/T4） | `State::tick(clock, tx) -> bool` 签名与语义；`crate::app::<Type>` 继续解析；`State` 字段名不变 | `view.rs`、`scenes/`、`tests/` |
| C（T5/T6） | `crate::ui::<fn>` 继续解析；`crate::ui::home::{home, receive, send, history, tx_detail, rename_dialog}` 继续解析 | 所有屏幕、`view.rs` |
| 全部 | `src/view.rs`、`src/theme.rs` 不动 | — |

实现方式：

- T4 把类型搬到 `app/<feature>.rs` 时，`app.rs` 写 `pub use lock::LockState;` 等再导出；`impl State` 的方法名不变，天然只有一条路径。
- T5 把控件搬到 `ui/kit/*` 时，`ui/mod.rs` 写 `mod kit; mod chrome; pub use kit::*; pub use chrome::*;`；模块本身保持私有，只留 `ui::primary(...)` 一套公开路径，现有调用点一行不改。
- T6 保留 `src/ui/home.rs` 作为模块根，只写 `mod send; mod receive; ... pub use ...;`；`view.rs` 的 `home::send` 等路径不变。
- T1 的 `scenes/mod.rs` 负责 `SCENES` 和公共夹具；场景函数改 `pub(crate)`，只改可见性，不改签名。

### 3.4 三条泳道与推荐排期

```
Lane A（lib.rs）      T1 scenes ──► T2 tests
Lane B（app）         T3 tick   ──► T4 app split
Lane C（ui）          T5 kit    ──► T6 home split
```

- **Lane 内部串行**：T1→T2、T3→T4；T5 与 T6 可以先后做，也可以两人并行（同一 worktree 下不行，见 §3.5）。
- **推荐并行度**：
  - 两个人：A + C 先并行，B 单独做（B 最贵，也最需要一段没人改 `app.rs` 的窗口）。
  - 三个人：A/B/C 各一条 worktree；B 是长杆，A、C 先合。
  - 一个人：A → C → B，按“先小后大、先易后难”的顺序，B 放到最后。

### 3.5 环境层面的“不能并发”

| 操作 | 能否同时 | 说明 |
|---|---|---|
| 同一 worktree 里两个 `cargo build/check/test` | ❌ 排队 | Cargo 锁 `target/`；不要指望并行加速，反而互相等 |
| 两个 worktree 各自构建 | ✅ | 各自 `target/`，但要各自冷编译一遍 Rune；磁盘和时间成本要算进去 |
| 两个 `polygon-wallet.exe` | ❌ | 会锁 `target/debug/polygon-wallet.exe`；测完先关窗口 |
| 快照脚本多个场景同时跑 | ⚠️ 串行 | 一个进程一个场景，循环跑；不要并发抢 GPU/日志 |
| `dev.sh -Watch` + 改文件 | ❌ | 会不停重建/重启；重构期间停掉 watcher，手动跑门禁 |
| 两个写者同一 worktree | ❌ | git index、target、窗口都会互相踩；一条泳道一个 worktree |
| 功能开发改 `app.rs` 时做 Lane B | ❌ | 等对方提交并让出该文件，或只搬独立簇（persist/lock/setup/send worker） |
| 功能开发只改 `locales/` / `ui/list.rs` | ✅ | 与三条泳道文件不相交 |

**worktree 路径规则**：`Cargo.toml` 用相对路径 `../rune`，所以 worktree 必须落在 `D:\web\` 下（`D:\web\rune` 的兄弟目录）：

```powershell
git worktree add ..\wallet-lane-a -b refactor/lane-a-scenes
git worktree add ..\wallet-lane-b -b refactor/lane-b-app
git worktree add ..\wallet-lane-c -b refactor/lane-c-ui
```

不要建在 `D:\web\wallet\.worktrees\...` 或系统临时目录：`../rune` 会找不到。

### 3.6 与正在进行的开发并发

每次开一条泳道前，先查一次（只查一次，不轮询）：

```powershell
git status --short
git log --oneline -3
Get-CimInstance Win32_Process | Where-Object {
  $_.CommandLine -match 'dev\.sh|cargo-watch|cargo (run|build|check|test)|rune dev|polygon-wallet'
} | Select-Object ProcessId, ParentProcessId, Name, CommandLine
```

- 如果目标文件（`lib.rs` / `app.rs` / `ui/mod.rs` / `ui/home.rs`）有别人未提交的改动：**等对方提交并让出**，不要 `checkout --`、`reset --hard`、`stash`。
- 如果让不出：降低范围——Lane B 只搬 `persist`、`lock`、`setup`、`send worker` 这些独立簇，其余 handler 留在 `app.rs`，等下一个窗口。
- 合并顺序：A → C → B，或任意顺序（文件不相交）；冲突通常意味着路径契约被破坏，先停下来查，不要硬解。

### 3.7 合并与分支

- 每个 Lane 一条短分支，验收后立即合回 `main`，再开下一组；不要一条长分支挂 4–5 天。
- 合并前必须在该分支上跑完 §6 的验收；不要让下一个 Lane 建立在未验证的基线上。
- 回滚：`pre-refactor` 标签 + 每 Lane 的提交序列，`git revert <commit>` 即可；不 reset 别人的工作。

---

## 4. 任务总表

| ID | 任务 | 写入面 | 依赖 | 预计 | 并发 |
|---|---|---|---:|---:|---|
| T0 | 基线、标签、parity 脚本 | `scripts/`、tag | — | 0.5 d | 全局串行 |
| T1 | `lib.rs` 场景 → `scenes/` | `lib.rs`、`scenes/**` | T0 | 0.5 d | Lane A，与 T2 串行 |
| T2 | `lib.rs` 测试 → `src/tests/` | `lib.rs`、`tests/**` | T1 | 0.5–1 d | Lane A，与 T1 串行 |
| T3 | `tick` → `app/tick.rs`，拆排空方法 | `app.rs`、`app/tick.rs` | T0 | 0.5 d | Lane B，与 T4 串行 |
| T4 | `app.rs` 按功能拆分 | `app.rs`、`app/*.rs` | T3 | 1.5–2 d | Lane B，与 T3 串行 |
| T5 | `ui/mod.rs` → `ui/kit/` + `chrome` | `ui/mod.rs`、`ui/kit/**`、`ui/chrome.rs` | T0 | 0.5–1 d | Lane C，可与 T6 并行 |
| T6 | `ui/home.rs` → `ui/home/*` | `ui/home.rs`、`ui/home/**` | T0 | 0.5–1 d | Lane C，可与 T5 并行 |
| T7 | 可选：`tests/arch.rs` 边界检查 | `tests/arch.rs`（新增） | T1–T6 建议 | 0.5 d | 与任意任务可并行 |
| T8 | 更新 `AGENTS.md` / `rune.toml` | `AGENTS.md`、`rune.toml` | T1–T6 | 0.5 d | 最后做 |
| T9 | 清理基线、worktree、临时脚本 | 临时目录 | T8 | 0.2 d | 全局串行 |

总工期：串行 5–7 个专注日；A+C 并行约 3.5–5 个日历日。

### 4.1 按预算选范围

| 范围 | 任务 | 工期 | 收益 |
|---|---|---:|---|
| 最小 | T0 + T1 + T2 | 1–1.5 d | 拿掉最大文件的测试/场景仓库属性，`lib.rs` 回到组合根 |
| 标准（推荐） | T0–T6 | 4–6 d | 三个热点全部落到功能文件；并发冲突面最小 |
| 完整 | T0–T9 | 5–7 d | 加边界检查、热补丁覆盖 `app/**`、文档同步 |

---

## 5. 任务详情

### T0 基线（0.5 d，必须先做）

1. 确认工作区干净、没有并发写者（§3.6）；记录 `git rev-parse HEAD`。
2. 打标签、开第一条分支：

```powershell
git tag pre-refactor
git switch -c refactor/lane-a-scenes
```

3. 构建并记录场景、测试数：

```powershell
cargo build
$out = "C:\Users\upn36\AppData\Local\Temp\opencode\wallet-refactor\before"
New-Item -ItemType Directory -Force $out | Out-Null
(.\target\debug\polygon-wallet.exe --list-scenes) | Set-Content "$out\scenes.txt"
cargo test 2>&1 | Tee-Object "$out\tests.txt"
```

4. 全场景快照（串行循环）：

```powershell
$scenes = Get-Content "$out\scenes.txt"
foreach ($s in $scenes) {
  .\target\debug\polygon-wallet.exe --scene $s --settle --tree "$out\$s.json"
  .\target\debug\polygon-wallet.exe --scene $s --settle --scale 2 --snap "$out\$s.png"
}
```

5. 写 `scripts/refactor-parity.ps1`（可提交，T9 再决定去留）：
   - 先比 `scenes.txt` 的顺序与数量；
   - 再逐场景比 `--tree` JSON，**屏蔽 `loopPhase` 和 `cursor`**，只比 `path/key/testId/role/label/text/rect`；
   - PNG 先比字节；不一致再解码比像素（`.NET System.Drawing`，本机没有 ImageMagick）；
   - 有差异非零退出。
6. 验收：基线全绿；parity 脚本对 before/after 同一份数据返回 0；场景数 63、测试收集数 172（171 passed + 1 ignored，以本次实测为准）。
7. T1 固定场景时钟后，重新截一套 `base-t1` 作为 T2–T6 的对照基线；`before` 只用于 T1 的“除时间外无差异”检查。

### T1 场景搬出 `lib.rs`（0.5 d）

**目标**：`lib.rs` 只留 crate 文档、`mod` 声明、`poll`、`start`、`SCENES` 的 `use`。

| 目标文件 | 场景 |
|---|---|
| `scenes/list.rs` | 9 个 `list*` |
| `scenes/lock.rs` | 4 个 `lock*` |
| `scenes/setup.rs` | 5 个 `setup*` + `setup-ru` / `setup-hi` / `setup-hi-password` |
| `scenes/create.rs` | `create-name`、`create-name-working` |
| `scenes/home.rs` | `home*`、`history*`、`tx-detail*`、`receive`、`home-rename` / `home-remove` / `home-remove-error` |
| `scenes/send.rs` | 6 个 `send*` + `scan` |
| `scenes/backup.rs` | 8 个 `backup*` |
| `scenes/settings.rs` | `settings-app`、`password-change`、3 个 `guide*` |
| `scenes/locales.rs` | `zh-cn`、`ru`、`hi` |

步骤：

1. 新建 `scenes/mod.rs`：放 `SCENES`、`SCENE_WALLET` / `SCENE_RECIPIENT` / `SCENE_TX_HASH` / `SCENE_GENERATED_PASSWORD` / `SCENE_BACKUP_KEY`、`scene_wallets` 等公共夹具。
2. 按上表切文件；函数体逐字复制，只加 `use crate::app::State;` 等必要 import。
3. `SCENES` 和每个被 `SCENES` 引用的场景函数改 `pub(crate)`；公共夹具也是 `pub(crate)`。
4. `lib.rs`：`mod scenes;` + `use scenes::SCENES;`；`start()` 其余不动。
5. 固定场景时钟：新增 `scenes::SCENE_NOW`，在 `scene_wallets`、`scene_list_many`、`scene_transfers` 里写入 `s.now`；并在 `State::tick` 里让 `is_scene` 不跟随墙上时钟（`let now = if self.is_scene { self.now } else { now_ms() };`）。没有这一步，`tx-detail` 和相对时间标签会随截图日期变化，任何两次截图都不可能逐字节相同。这是 fixture 修正，单独提交，不算用户可见行为变更；它也是 T1 唯一触碰 `src/app.rs` 的地方。

退出条件：`lib.rs` 生产部分 ≤ 250 行（测试还在，文件总行仍约 2,950；T2 后才 ≤ 200）；场景数量、名字、顺序与基线一致；`--list-scenes` 输出不变。

提交：
1. `refactor: move scene fixtures out of lib.rs`
2. `fix: pin the scene clock so snapshots are reproducible`

### T2 测试搬出 `lib.rs`（0.5–1 d）

**目标**：`lib.rs` 只保留 `#[cfg(test)] mod tests;`，测试按功能进 `src/tests/`。

| 目标文件 | 测试组（按内容归位，不只看名字） |
|---|---|
| `src/tests/testkit.rs` | `rt`、`settle`、`advance`、`tap`、`type_into`、`swipe`、`swipe_touch`、`bind_password`、`install_key`、`wait_send`、`wait_create`、`qr_png`、`funded_review`、`backup_state`、`tight_gas_send` |
| `src/tests/layout.rs` | 手机/平板/标题栏/弹层尺寸 5 条 |
| `src/tests/list.rs` | 列表、搜索、排序、拖拽、菜单 15 条 |
| `src/tests/home.rs` | 首页、收款、历史、详情、滑动返回 13 条 |
| `src/tests/create.rs` | 创建向导、备份提示 6 条（其中 1 条 Linux-only，Windows 上不编译） |
| `src/tests/send.rs` | 发送、扫码、签名、回执、gas 16 条 |
| `src/tests/backup.rs` | 备份警告、QR、文件对话框 5 条 |
| `src/tests/password.rs` | 改密 1 条 |
| `src/tests/settings.rs` | 语言、布局、外观、引导 7 条 |
| `src/tests/wallets.rs` | 重命名、删除 3 条 |
| `src/tests/setup.rs` | 初始化、锁、云端、密钥 10 条 |
| `src/tests/scenes.rs` | `every_screen_has_a_scene_that_renders` |

步骤：

1. 新建 `src/tests/mod.rs`（由 `lib.rs` 的 `#[cfg(test)] mod tests;` 引入）和 `testkit.rs`。
2. 助手函数放 `testkit.rs`，兄弟文件用 `use super::testkit::*;`；crate 根的类型用显式 `use crate::app::...`，不要依赖 `use super::*` 的传递。
3. 每个测试函数逐字复制，断言、`.key`、文案不改。
4. `app.rs` 末尾的 7 个测试、`ui/home.rs` 末尾的 1 个测试**不搬到这里**：它们测的是 `State` 方法 / 被测函数，随 T4、T6 落到对应功能文件。
5. `a_wallet_created_end_to_end_lands_in_the_vault_and_the_cloud` 带 `#[cfg(target_os = "linux")]`，搬进 `src/tests/create.rs` 时保留这个 cfg 和 `#[ignore]`。
6. 每搬一个文件跑 `cargo check --all-targets`；全部完成后跑 `cargo test`。

退出条件：测试数与基线一致（Windows：172 收集 / 171 passed / 1 ignored，无新增 ignored）；`lib.rs` ≤ 200 行；`cargo test` 全绿；`--tree` 与基线一致。

提交：`refactor: move the headless test suite into src/tests`

### T3 `tick` 拆成排空方法（0.5 d）

**目标**：`src/app.rs` 里只留一行 `mod tick;`；`tick` 本体进 `src/app/tick.rs`，365 行拆成可单独审查的 `drain_*` 方法。

`tick` 当前的实际顺序（**必须保持不变**）：

| 顺序 | 段 | 建议方法 |
|---:|---|---|
| 1 | 窗口最大化还原 | `restore_window` |
| 2 | 秒级时钟 `now` | `age_clock` |
| 3 | 启动锁 worker | `drain_lock` |
| 4 | 列表/首页/历史的分钟唤醒 | `wake_relative_times` |
| 5 | toast 到期 | `drain_toast` |
| 6 | 扫码会话 | `drain_scan` |
| 7 | 刷新结果 | `drain_refresh` |
| 8 | 历史分页 | `drain_history` |
| 9 | setup worker | `drain_setup` |
| 10 | 首次云端读取 | `drain_load` |
| 11 | profile 写入 worker | `drain_persist` |
| 12 | 发送 worker | `drain_send` |
| 13 | 回执检查 | `drain_receipts` |
| 14 | 创建 worker | `drain_create` |
| 15 | 改密 worker | `drain_password` |
| 16 | 备份 worker | `drain_backup` |

规则：

- 每个方法返回 `bool`，`tick` 里 `changed |= self.drain_x(clock, tx);`。
- `tx.wake_at(...)` 的调用留在原方法内，时机不变。
- 不放宽/收紧任何 `try_recv` 循环；不合并“一个答案”与“排空所有答案”的语义。
- `tick` 仍是 `pub fn tick(&mut self, clock: f64, tx: &mut rune::Tx) -> bool`。
- T3 阶段**不需要改任何可见性**：`app::tick` 是 `app` 的子模块，能访问父模块的私有方法；这是先做 T3 的原因。

退出条件：`app.rs` 减少约 365 行；`cargo test` 全绿；`--tree` 一致；重点看发送/锁/扫码三个场景。

提交：`refactor: move the tick dispatch into app/tick.rs`

### T4 `app.rs` 按功能拆分（1.5–2 d）

**目标**：`app.rs` 只留 `Screen`、`Menu`、`State`、`Default`、通用访问器、共享错误映射、`mod` 声明与再导出。

| 模块 | 类型 / 方法 |
|---|---|
| `app.rs` | `Screen`、`Menu`、`State`、`Default`、`with_wallets`、`wallet`、`wallet_mut`、`back`、`cloud_failure`、`mod` + `pub use` |
| `app/tick.rs` | `tick`（T3 已完成） |
| `app/lock.rs` | `LockStage`、`LockState`、`LockEvent`、`locked`、`begin_unlock`、`retry_unlock`、`spawn_gate`、`apply_lock_event`、`finish_unlock`、`open_gate_settings`、`unlock_with_password`、`clear_lock_password` |
| `app/setup.rs` | `SetupPassword`、`SetupStep`、`SetupForm`、`SetupEvent`、`LoadEvent`、`check_setup`、`resume_setup`、`ensure_generated_password`、`refresh_generated_password`、`attach_remote`、`load_wallets`、`apply_load_event`、`after_ready`、`setup_back`、`set_setup_mode`、`toggle_saved`、`setup_next`、`setup_begin`、`apply_setup_event`、`clear_setup`、`retry_cloud` |
| `app/list.rs` | `toggle_list_edit`、`sort_wallets`、`open_wallet_by_address`、`wallet_index`、`front_order`、`move_wallet`、`move_wallet_to_top`、`request_order_saves` |
| `app/create.rs` | `CreateForm`、`CreateEvent`、`start_create`、`reset_create`、`create_wallet`、`apply_create_event`、`create_failure` |
| `app/home.rs` | `WalletDetail`、`HistoryState`、`HistoryResult`、`RefreshResult`、`open_receive`、`open_tx_detail`、`close_tx_detail`、`open_history`、`load_history_page` |
| `app/send.rs` | `SendStage`、`SendForm`、`SendEvent`、`SendJob`、`ReceiptCheck`、`run_send`、`clear_send_form`、`open_send`、`send_problem`、`send_hint`、`gas_limit`、`fee`、`send_amount_raw`、`review_send`、`confirm_send`、`send_checking`、`start_receipt_check`、`check_receipt`、`apply_send_event` |
| `app/scan.rs` | `open_scan`、`retry_scan`、`request_scan_image`、`request_scan_image_bytes`、`scan_dialog_failed`、`scan_fail`、`apply_scan_text` |
| `app/backup.rs` | `BackupStage`、`BackupForm`、`BackupEvent`、`BackupFailure`、`open_backup`、`dismiss_backup_prompt`、`backup_proceed`、`backup_back`、`backup_open_file`、`backup_show_qr`、`backup_begin_save`、`backup_save`、`backup_save_to`、`backup_save_cancelled`、`backup_save_failed`、`start_backup`、`backup_done`、`apply_backup_event`、`forget_backup`、`clear_backup_fields`、`backup_failure_key` |
| `app/password.rs` | `PasswordForm`、`PasswordEvent`、`open_password_change`、`refresh_new_password`、`toggle_password_saved`、`reset_password_form`、`password_begin`、`apply_password_event`、`password_failure` |
| `app/settings.rs` | `UiLayout`、`LayoutField`、`open_app_settings`、`open_guide`、`set_layout`、`persist_prefs`、`show_toast`、`set_locale`、`set_appearance` |
| `app/wallets.rs` | `begin_rename`、`cancel_rename`、`commit_rename`、`open_remove`、`cancel_remove`、`clear_remove_password`、`remove_wallet` |
| `app/persist.rs` | `Persist`、`persist_channel`、`save_wallet_now`、`save_wallet_soon`、`wallet_named`、`delete_wallet_now`、`flush_persist`（及现有 worker） |
| `app/sync.rs` | `start_refresh`（刷新、历史、回执的辅助按行数决定是否再合并） |

步骤与可见性规则：

1. `src/app.rs` 保持模块根（`src/app.rs` + `src/app/` 目录可以并存）；不要 `git mv` 成 `app/mod.rs`，减少一次全量路径变化。
2. **类型先搬、方法后搬**：先只移动定义，`app.rs` 用 `pub use` 再导出，`cargo check` 通过后再搬行为。
3. 现在 `pub` 的类型继续 `pub`（它们是 `State` 的公开字段类型）；新增的私有 helper 至少 `pub(super)`（`app::tick` 和兄弟模块都能看见）。
4. 一个功能一个提交：lock → setup → list → create → home → send → scan → backup → password → settings → wallets → persist → sync。
5. `app.rs` 末尾的 7 个测试随被测功能落到对应 `app/<feature>.rs` 的 `#[cfg(test)] mod tests`；不要搬到 `src/tests/`。
6. `State` 字段保持扁平，不改名、不重组；`impl State` 分散到多个文件是纯组织手段。

退出条件：`app.rs` ≤ 600 行；`app/tick.rs` ≤ 250 行；单文件无 > 600 行；`cargo test` 全绿；`--tree` 一致；`rune.toml` 之后能热补丁 `app/**`。

提交：按功能约 12 条，前缀 `refactor: split app state for ...`，最后一条是 `refactor: re-export the moved app types`（或与对应功能合并）。

### T5 `ui/mod.rs` → `ui/kit/` + `ui/chrome.rs`（0.5–1 d）

| 目标 | 内容 |
|---|---|
| `ui/kit/typography.rs` | `TITLE`、`HEADING`、`AMOUNT`、`BODY`、`LABEL`、`CAPTION`、`MICRO`、`MONO`、`BODY_LH`、`CAPTION_LH` |
| `ui/kit/layout.rs` | `section`、`section_row`、`body`、`footer`、`actions`、`card`、`tap_card`、`divider`、`empty` |
| `ui/kit/controls.rs` | `primary`、`primary_tx`、`secondary`、`secondary_tx`、`primary_icon`、`danger_tx`、`nav_row_tx`、`labelled`、`input`、`input_trailing`、`ack` |
| `ui/kit/chips.rs` | `network_pill`、`address_chip`、`hash_chip`、`copy_chip`、`secret_value`、`SECRET_COPY_HOLD` |
| `ui/kit/qr.rs` | `qr`（以及它专用的 cells/helper） |
| `ui/kit/feedback.rs` | `notice`、`toast` |
| `ui/kit/overlay.rs` | `sheet`、`dialog` |
| `ui/chrome.rs` | `titlebar`、`window_button`、`header`、`bottom_menu`、`menu_button`、`screen`、`swipe_back`、`gate_screen`、`frame`、`PHONE` |
| `ui/mod.rs` | 只做 `mod kit; mod chrome; pub use ...` 和现有屏幕模块声明 |

规则：

- `ui/mod.rs` 只再导出 `pub` 项；`window_button` / `menu_button` 是私有 helper，和它们唯一的调用者一起搬进 `chrome.rs`，跨文件用 `pub(super)`。
- `ui/kit/mod.rs` 只做 `pub use`，保证 `ui::primary(...)` 等现有路径不变；不要顺手改几百个调用点。
- `kit` / `chrome` 用私有 `mod` + `pub use`，不要 `pub mod`：否则 `ui::kit::primary` 和 `ui::primary` 会变成两套公开路径，正好抵消“一个落点”的收益。
- `src/theme.rs` 不动（它是 app/ui/tests 共用的设计令牌，搬进 `ui/` 只会让所有 `crate::theme` 变成 `crate::ui::theme`，零收益）。
- 不改任何 `.key`、`.test_id`、`.role`、`.label`、颜色、尺寸、动效。

退出条件：`ui/mod.rs` ≤ 150 行；`cargo test` 全绿；`--tree` 一致；浅色/深色各抽 3 个场景看 PNG。

提交：
1. `refactor: split the UI kit out of ui/mod.rs`
2. `refactor: split ui/chrome from the kit`

### T6 `ui/home.rs` → `ui/home/*.rs`（0.5–1 d）

| 目标 | 内容 |
|---|---|
| `ui/home.rs` | 模块根：`mod ...; pub use ...;`，保留 `home`、`rename_dialog` 的公开路径 |
| `ui/home/balance.rs` | `balance_card`、`asset_row`、`backup_prompt_card`、`action_row` |
| `ui/home/receive.rs` | `receive` |
| `ui/home/activity.rs` | `activity_header`、`tx_row`、`activity_card`、`history_list`、`history`、`home_tx_key`、`history_tx_key`、`pager_note` |
| `ui/home/detail.rs` | `tx_detail`、`detail_field`、`format_time`、`local_datetime`、`signed_amount`（+ 末尾那个测试） |
| `ui/home/send.rs` | `send`、`max_button`、`scan_icon`、`info_row`、`text_row`、`asset_picker`、`signing_track` |

规则：

- 保留 `src/ui/home.rs` 作为根文件，不改成 `ui/screens/home/mod.rs`；`view.rs` 的 `home::send` 路径因此一行不改。
- 只 `pub use` 公开屏（`home`、`rename_dialog`、`receive`、`history`、`tx_detail`、`send`）；私有 helper 跟调用者留在子模块，跨文件用 `pub(super)`，不要 `pub use` 扩大公开面。
- 末尾的 1 个测试（`a_transfer_time_is_absolute_in_its_zone`）随 `format_time` 进 `detail.rs` 的 `mod tests`。
- 不改任何可见文案、key、布局。

退出条件：`ui/home.rs` ≤ 80 行；`cargo test` 全绿；`--tree` 一致；`home`、`send-review`、`tx-detail` 三张 PNG 与基线一致。

提交：`refactor: split the wallet screens out of ui/home.rs`

### T7 可选：`tests/arch.rs` 边界检查（0.5 d）

只在 T1–T6 合并后做；不阻塞主线。

- 用 `env!("CARGO_MANIFEST_DIR")` 扫源码，规则：
  - `src/ui/**` 禁止 `std::fs`、`ureq`、`keyring`、`std::env`、`std::thread`；
  - `src/view.rs` 禁止 `println!`、`sleep`、`Instant::now`、`std::fs`；
  - `src/model.rs` / `evm.rs` / `qr.rs` / `seal.rs` 禁止 `rune::`（注释行除外）；
  - 文件行数超预算时 warning；硬上限（`lib.rs` 200、`ui/mod.rs` 150）直接断言。
- 注释行不算；命中时打印 `文件:行:片段` 并 panic。
- **不要**写成 `scripts/check-arch.py`：本机 `python3` 是 Microsoft Store 占位别名，`-Check` 会跳过，等于门禁空转；`cargo test` 在 Windows 上也一定跑。

### T8 文档与热补丁（0.5 d，最后做）

- `rune.toml`：`patch` 增加 `"src/app.rs"`、`"src/app/**/*.rs"`（T4 之后；`app/tick.rs` 的 handler 是热补丁最值钱的部分）。
- `AGENTS.md` → **Shape**：换成新目录树，保留 `theme.rs`、`store.rs`、`i18n.rs`、`seal.rs`、`pepper.rs`、`prefs.rs`、`scan.rs`、`list_order.rs` 在顶层；说明 `src/app.rs` + `src/app/` 并存、`src/ui/home.rs` + `src/ui/home/` 并存。
- `AGENTS.md` → **Commands**：仍是三道门禁；边界检查（如果做了 T7）是 `cargo test` 里的 `tests/arch.rs`，不新增脚本。
- 在 **Learnings** 记录三条（实现后确认）：
  1. 按功能切 `app`，不按类型切；
  2. `impl State` 分散到子模块时，跨模块调用的私有方法至少 `pub(super)`；
  3. 并行重构靠“路径契约”，根文件只能有一个写者。
- `src/lib.rs` 顶部 crate 文档补一句 `scenes/`、`tests/`、`app/` 的新位置（T2 之后，属 Lane A，可在 T2 提交里顺手改，避免 T8 再碰 `lib.rs`）。

### T9 收尾（0.2 d）

- 删除基线临时目录（`C:\Users\upn36\AppData\Local\Temp\opencode\wallet-refactor`）和不再需要的 parity 脚本（要保留就写进 `scripts/` 并在 AGENTS 说明用途）。
- 删除 worktree：`git worktree remove ..\wallet-lane-a` 等。
- 最后跑一遍完整门禁；确认没有 `target/`、快照、日志进仓库。

---

## 6. 验证协议

### 6.1 每个提交

```powershell
cargo check --all-targets
cargo test
git diff -M --stat
```

- 纯移动提交：增删行大致相等；整文件移动应被 `git diff -M` 识别为 rename。
- 拆分型提交（一个文件变多个）：不要求 rename 检测，改为抽样 diff——函数体逐字相同（缩进可因模块层级变化）。
- 每个提交独立可编译；不要“先删后建”留下中间不可编译状态。

### 6.2 每个 Lane 结束

```powershell
./dev.sh --check          # Windows: 脚本工具\启动钱包界面.cmd -Check
cargo run -- --list-scenes
```

再跑 parity：

- `--tree`：屏蔽 `loopPhase`（`list-loading` 的循环进度）与 `cursor`，逐字段比 `path/key/testId/role/label/text/rect`；
- `--tree` 里的绝对时间戳（`YYYY-MM-DD HH:MM:SS UTC±HH:MM`）归一化为 `<time>`；场景时钟已固定到 `scenes::SCENE_NOW`，所以时间文本本身也应当一致；
- `--snap`：先比 PNG 字节；不一致再解码比像素；
- 宽视口代表场景：`list`、`home`、`settings-app` 的 `--size 768x1024` / `--size 844x390` 树一致；平板布局由 `Runtime::set_viewport` 的两条测试负责，不靠快照；
- 人工看 3 张关键截图：`home`、`send-review`、`settings-app`（浅色/深色各一遍）。

### 6.3 不允许的捷径

- 不为了让测试过而改断言、改 key、改文案。
- 不在同一个提交里既搬文件又改行为。
- 不删测试、不加 `#[ignore]`。
- 不依赖 `python3` / ImageMagick：本机 `python3` 是 Store 占位，`-Check` 会跳过；跳过不算通过。
- 不在测试还开着窗口时跑 `cargo run -- --snap`（exe 被锁）。

---

## 7. 验收标准

- [ ] `lib.rs` ≤ 200 行，只含组合根。
- [ ] `app.rs` ≤ 600 行；`app/tick.rs` ≤ 250 行；`app/*.rs` 单文件 ≤ 450 行。
- [ ] `ui/mod.rs` ≤ 150 行；`ui/home.rs` ≤ 80 行；`ui/home/*.rs` ≤ 350 行。
- [ ] 场景数量、名字、顺序与 T0 基线一致（预计 63）。
- [ ] 测试全部通过，数量与 T0 基线一致（Windows：172 收集 / 171 passed / 1 ignored），无新增 `#[ignore]`。
- [ ] 全场景 `--tree` 屏蔽 `loopPhase`/`cursor` 后与基线逐字段一致；关键 PNG 一致。
- [ ] 没有改 `.key` / `.test_id` / `.role` / `.label` / 文案 / 存储格式 / SQL / 场景名。
- [ ] `cargo check --all-targets`、`cargo test`、`./dev.sh --check` 通过。
- [ ] `rune.toml` 已覆盖 `src/app.rs` 与 `src/app/**/*.rs`。
- [ ] `AGENTS.md` 的 Shape 与新目录一致。
- [ ] 兼容再导出只保留一层（`ui/mod.rs`、`app.rs` 的 `pub use`），没有“每个东西两个路径”的债务。

---

## 8. 风险登记

| 风险 | 概率 | 影响 | 缓解 |
|---|---|---|---|
| 与并发会话/功能开发冲突 | 高 | 高 | 每条泳道一个 worktree；开工前查 `git status`/进程；正在被改的文件最后拆；冲突时等对方提交，不 reset/stash |
| worktree 里 `../rune` 路径失效 | 高 | 高 | 只建在 `D:\web\wallet-*`；不建在仓库内部或临时目录 |
| `tick` 拆分改变顺序/唤醒时机 | 中 | 高 | 只提取、不改逻辑；按 §5 T3 的顺序表逐段搬；发送/锁/扫码场景重点看 |
| 私有 helper 可见性/模块路径错误 | 中 | 中 | 每搬一个文件立刻 `cargo check`；跨模块用 `pub(super)`，类型保持 `pub` |
| `--tree` 意外变化（key/role） | 中 | 高 | parity 脚本；移动时禁止改属性 |
| 基线随 HEAD 漂移 | 中 | 中 | T0 重取；合并前重取；只比两棵树都有的场景 |
| 门禁被静默跳过 | 中 | 中 | 只认实际跑过的输出；不用 python/ImageMagick 依赖 |
| 文件拆太碎，反而难找 | 低 | 中 | 以功能为单位，不按类型切；保留根文件与再导出 |
| 热补丁失效导致频繁整机重建 | 低 | 低 | 重构期间停 watcher；T8 把 `app/**` 加进 `rune.toml` |
| 范围蔓延（顺手改 UI/逻辑） | 中 | 高 | 本文的非目标清单；review 只看移动 |

回滚：`pre-refactor` 标签 + 每 Lane 的提交序列；`git revert <commit>`，不 `reset --hard` 别人的改动。

---

## 9. 提交序列

### 单人顺序

1. `chore: record the refactor baseline`
2. `refactor: move scene fixtures out of lib.rs`（T1）
3. `refactor: move the headless test suite into src/tests`（T2）
4. `refactor: split the UI kit out of ui/mod.rs`（T5）
5. `refactor: split ui/chrome from the kit`（T5）
6. `refactor: split the wallet screens out of ui/home.rs`（T6）
7. `refactor: move the tick dispatch into app/tick.rs`（T3）
8. `refactor: split app state for lock/setup/list/create`（T4）
9. `refactor: split app state for home/send/scan`（T4）
10. `refactor: split app state for backup/password/settings/wallets`（T4）
11. `refactor: split app persistence and sync`（T4）
12. `chore: extend the hot-patch globs to app/`（T8）
13. `docs: record the modular layout in AGENTS.md`（T8）

### 三泳道顺序

```
main ──► pre-refactor
          ├─ lane-a: T1 ─► T2 ─────────────┐
          ├─ lane-b: T3 ─► T4 ─────────────┼─► merge A → C → B ─► T7? ─► T8 ─► T9
          └─ lane-c: T5 ─► T6 ─────────────┘
```

- 每条 Lane 验收后立即合回；不要三条长分支各挂 4–5 天。
- A 先合（`lib.rs` 变小，后续冲突面下降），然后 C，最后 B。
- 合并出现冲突时，先检查是否破坏了 §3.3 的路径契约；不要用“两边都保留”硬解。

---

## 10. 明确不做的事（复评条件）

| 不做 | 理由 | 什么时候再评估 |
|---|---|---|
| `domain/` 目录 | 现有纯模块实测已无 `rune::`；再套一层只增加路径和再导出 | 纯模块开始依赖 UI/平台，或需要第二个 app 复用 |
| `wallet-core` 独立 crate | 测试已在 trait 边界 mock；拆 crate 会让 `../rune` 路径、Android/iOS 交叉编译、多 target 构建更复杂 | `cargo test --no-run` 冷启动 > 5 分钟，或纯逻辑改动仍要重编 Rune/GPU 栈 |
| 多 `State` / actor / async runtime | 破坏单 tick、view 无锁、场景可渲染的约定 | 有多个独立入口或真正的并发 UI 需求 |
| 按类型切文件（所有 struct 一个文件） | 与“改一个功能只碰一个文件”相反 | 永不 |
| 兼容层长期保留两套路径 | 会抵消拆分收益 | 已完成一层再导出，不额外叠加 |

---

## 附录 A：文件搬迁总表

| 现在 | 目标 |
|---|---|
| `src/lib.rs`（场景） | `src/scenes/*.rs` |
| `src/lib.rs`（测试） | `src/tests/*.rs` + `src/tests/testkit.rs` |
| `src/app.rs` | `src/app.rs`（根）+ `src/app/{tick,lock,setup,list,create,home,send,scan,backup,password,settings,wallets,persist,sync}.rs` |
| `src/ui/mod.rs` | `src/ui/kit/*` + `src/ui/chrome.rs` + 再导出 |
| `src/ui/home.rs` | `src/ui/home.rs`（根）+ `src/ui/home/*.rs` |
| `src/theme.rs`、`src/store.rs`、`src/i18n.rs`、`src/seal.rs`、`src/pepper.rs`、`src/prefs.rs`、`src/scan.rs`、`src/list_order.rs` | 不动 |
| `src/keys.rs`、`src/chain.rs`、`src/remote.rs`、`src/backup.rs`、`src/model.rs` | 本规划不动；它们的拆分是另一个独立议题，等有实际痛点再做 |

## 附录 B：并发速查卡

**可以同时开工**：

- `ui/kit/` 与 `ui/home/`（前提：先约定路径契约）
- Lane A 内部的 `scenes/*.rs` 各文件可以分给不同人写，但 `scenes/mod.rs` 只能有一个写者
- Lane A 与 Lane B
- Lane A 与 Lane C
- Lane B 与 Lane C
- `tests/arch.rs`（T7）与任何任务

**不能同时开工**：

- T1 与 T2（同一个 `lib.rs`）
- T1 与 T3/T4（T1 的时钟修正触碰 `app.rs`）
- T3 与 T4（同一个 `app.rs`）
- 任何两个任务写同一个文件
- 同一 worktree 的两个写者
- 同一 worktree 的两个 cargo 构建——会排队，别当并行
- 两个窗口 / 两个快照进程
- `dev.sh -Watch` 与文件搬迁
- T0 与任何任务
- T9 与任何任务

**开工前一句话检查**：

> 这个任务要写的文件，现在有没有另一个写者在写？如果有，换一条泳道或等。

---

## 11. As built（2026-12-07）

T0–T6 已完成，T8 的 `AGENTS.md` / `rune.toml` 已更新；T7（`tests/arch.rs`）是可选项，本轮未做；T9 的临时目录清理在最后执行。
所有改动都在工作区里顺序完成（没有开三条 worktree），因为本轮只有一个写者；文件面仍然按三条泳道分开，后续要并行时按 §3 的矩阵执行。

### 实际文件

| 文件 | 行数 | 说明 |
|---|---:|---|
| `src/lib.rs` | 131 | 组合根；场景/测试已搬走 |
| `src/app.rs` | 445 | `Screen`/`Menu`/`State`/`Default`/访问器/`pub use` |
| `src/app/tick.rs` | 76 | 只有 `tick` 和四个时间/窗口 helper |
| `src/app/load.rs` | 72 | 首次云端读取 |
| `src/app/send.rs` / `send/worker.rs` | 384 / 112 | 发送界面状态 / 签名广播 worker |
| `src/app/setup.rs` | 413 | 首次启动 + 锁之后的设置 |
| `src/app/backup.rs` | 328 | 备份流程 |
| `src/app/sync.rs` | 211 | 刷新、历史、回执排空 |
| `src/ui/mod.rs` | 20 | 只有 `mod kit/chrome; pub use` 和屏幕模块 |
| `src/ui/chrome.rs` | 258 | titlebar/header/menu/screen/frame/swipe-back |
| `src/ui/kit/*.rs` | 8–314 | typography/layout/controls/chips/qr/feedback/overlay/color |
| `src/ui/home.rs` | 62 | 模块根 + `rename_dialog` |
| `src/ui/home/dashboard.rs` | 193 | 钱包首页 |
| `src/ui/home/send.rs` / `send/parts.rs` | 311 / 185 | 发送屏 / 字段小组件 |
| `src/ui/home/activity.rs` | 280 | 首页活动 + 历史 |
| `src/ui/home/balance.rs` | 157 | 余额卡 |
| `src/ui/home/detail.rs` | 136 | 交易详情 + `format_time` 测试 |
| `src/ui/home/receive.rs` | 86 | 收款 |
| `src/tests/*.rs` | 1 个 `mod.rs` + `testkit.rs` + 10 个功能文件 | 82 个测试按功能归位 |

### 与计划的偏差

1. **T1 的时钟固定修改了 `app.rs` 一行**（`tick` 对 `is_scene` 不跟随墙钟）。这是为了让 `tx-detail` 和相对时间标签可复现；它使 T1 与 T3/T4 不能并行，T1 合并后才恢复三条泳道互不重叠。已写进 §3.2。
2. **T4 多了两个接缝**：`app/load.rs`（首次云端读取）和 `app/send/worker.rs`（签名/广播）。前者把 `setup.rs` 压到 413 行，后者把 `send.rs` 压到 384 行。
3. **T4 把 `drain_*` 放回功能文件**，`app/tick.rs` 只留调度（76 行），没有停在 400 行。
4. **T6 多了 `home/dashboard.rs` 和 `home/send/parts.rs`**：`home.rs` 从 1,372 行降到 62 行，`send.rs` 311 行；`ui/home.rs` 仍是模块根，`view.rs` 的 `home::home` / `home::send` 等路径不变。
5. **T7 未做**：没有新增 `tests/arch.rs`。`cargo test` 仍是 171 passed + 1 ignored；边界仍由现有测试与 review 保证。
6. **所有改动顺序完成**，没有真正开三条 worktree；但提交仍按 Lane A/B/C 分组，回滚粒度不变。

### 验证结果

- `cargo check --all-targets`：通过。
- `cargo test`：171 passed，0 failed，1 ignored（Linux-only 的端到端测试不参与 Windows 编译）。
- 场景：63 个，`--list-scenes` 顺序与基线一致。
- parity：63 个场景 / 69 棵树 / 63 张 PNG 与 `base-t1` 逐字节一致；`base-t1` 与 `base-t1b` 两次独立截图也一致。
- `base-t1` 与重构前 `before` 的唯一差异是 `tx-detail*` 的绝对时间（固定场景时钟导致），属于预期的 fixture 修正。
- `python3 scripts/check-keys.py`：本机 `python3` 是 Microsoft Store 占位；未改 `t!` / catalog，按计划不把“跳过”当“通过”，需要时在装有 Python 的环境里补跑。

### 提交

```
d85b723 refactor: move the scene fixtures into src/scenes
f922e75 chore: add a scene-parity checker for the refactor
1fa9172 refactor: move the headless test suite into src/tests
21dd8c4 refactor: move the tick dispatch into app/tick.rs
1ea501b refactor: split the app state by feature
8abbef1 refactor: move the feature drains and send worker next to their features
a67ebaa refactor: split the UI kit and chrome out of ui/mod.rs
70935f1 refactor: split the wallet screens out of ui/home.rs
```