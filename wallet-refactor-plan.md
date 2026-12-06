# Polygon Wallet 重构任务规划

- 状态：可执行。开工前只做一件事：按 §4.1 重新确认工作区干净、没有并发的写者
- 基线：`main` 的当前 HEAD（写作时 `ae9d9af`，修订时 `3d1e750`）。文档里的 rev 只用来描述
  当时的树，**开工时重新取一次**，别把它当基线
- 实测（`ae9d9af`，2026-12-07）：19,053 行 Rust，172 个测试（`lib.rs` 81 个），62 个场景，单个 crate（`cdylib` + `rlib`）。
  这三个数是**快照**，HEAD 每天都在长；验收以阶段 0 重新记录的数量为准，不认文档里的数字
- 目标工期：4–7 个专注日（不含可选的 workspace 拆分）；第 3 阶段是最大的一块，按 2 天估
- 最高原则：**零行为变化**。搬代码，不改 key、不改文案、不改存储格式、不改视觉。

---

## 0. 一页摘要

| 阶段 | 内容 | 产出 | 预计 |
|---|---|---|---|
| 0 | 基线：分支、标签、全场景树/图、门禁 | 可回滚的起点 + 对照数据 | 0.5 天 |
| 1 | `lib.rs` → `scenes/` + `tests/` + `testkit.rs` | 组合根 < 200 行 | 1 天 |
| 2 | `ui/mod.rs` → `ui/kit/` + `ui/chrome.rs`；`ui/home.rs` → `ui/screens/home/` | 每个文件只做一件事 | 1–1.5 天 |
| 3 | `app.rs` → `app/<功能>.rs` + `app/tick.rs` | 改一个功能只碰一个目录 | 2 天 |
| 4 | 纯领域文件进 `domain/`；`chain.rs` / `remote.rs` 内部拆分 + 边界检查 | 可独立测试的领域层 | 1 天 |
| 5（可选） | 抽 `wallet-core` crate | 秒级纯逻辑测试 | 1–2 天，需决策 |

做完后：`src/lib.rs` 只做组合，单文件基本落在 150–500 行（`app/mod.rs`、`app/tick.rs` 见预算例外）；新增/修改功能有固定落点；并发会话的冲突面从“四个巨型文件”降到“一个功能目录”。

---

## 1. 目标与非目标

### 目标

1. 按**功能接缝**拆分（列表、创建、首页、发送、备份、设置、锁、初始化），而不是按“类型”机械切。
2. 建立两条硬边界：
   - `src/domain/**` 不出现 `rune::`、`#[cfg(target_os)]`、网络（`ureq`）和 `std::fs`（纯 Rust，可无窗口测试）。
     落盘与平台路径不进 domain：`backup.rs` 只把纯编码搬进去，写盘留在 `src/backup.rs`；
     `store.rs` 的 `data_dir` 是 Android 沙箱路径，整个文件留在顶层。
   - `src/ui/**` 不出现网络、磁盘、密钥、时钟读取（view 保持纯）。
3. 测试跟功能走，`lib.rs` 不再承担测试仓库。
4. 文件有软上限：生产代码 500 行、测试 600 行；超过就按接缝拆。`lib.rs` ≤ 200 行。
5. 保持现有正确设计：单一 `State`、单一 `tick` 事件循环、端口 trait、`theme`/`ui` 设计令牌。

### 非目标（明确不做）

- 不重写业务逻辑，不顺手改 UI、文案、i18n、SQL、密钥格式。
- 不拆多个 `State`，不引入 actor / async runtime / 事件总线框架。
- 不引入新的状态管理库、依赖注入框架或代码生成。
- 不为了“看起来更架构”把 `ui` 和 `app` 拆成多个 crate（第 5 阶段单独决策）。
- 不动 `../rune` 框架代码；框架问题按 `AGENTS.md` → **Framework fixes** 走。

---

## 2. 现状审计

### 2.1 体量

> 行数按 `ae9d9af` 量，只用来判断批次大小，不要当验收值：修订期间就有新功能在往 `lib.rs`/`app.rs`
> 里加行。

| 文件 | 行数 | KB | 内容 |
|---|---:|---:|---|
| `src/app.rs` | 3324 | 126 | `State`、~130 个 handler、6 套状态机、持久化 worker、`run_send` |
| `src/lib.rs` | 3448 | 125 | 生产代码 ~686 行（启动 + 62 场景），测试 ~2761 行（81 个 `#[test]`） |
| `src/ui/home.rs` | 1372 | 46 | 首页、收款、发送、历史、交易详情、重命名 6 个界面 |
| `src/chain.rs` | 1056 | 37 | JSON-RPC + Blockscout 活动 + 回执 + FakeChain |
| `src/ui/mod.rs` | 1096 | 33 | 设计系统 + 应用 chrome + QR + 弹层 |
| `src/model.rs` | 800 | 28 | 纯领域（可保持） |
| `src/remote.rs` | 693 | 24 | D1 HTTP + SQL + 行映射 |
| `src/keys.rs` | 657 | 25 | 信封 + 钱包行（可再分） |

其余 40 个文件 ≤ 470 行，不需要动。

### 2.2 问题清单

- **P1** `app.rs` 把互不相关的功能塞进一个 `impl State`：改发送要翻过备份、密码、设置。
- **P2** `lib.rs` 同时是入口、场景仓库和测试仓库；每加一个测试都碰最大的文件。
- **P3** `ui/home.rs` 是 6 个屏一个文件；`ui/mod.rs` 是“设计系统 + 应用外壳 + 弹层”三种东西。
- **P4** `chain.rs` / `remote.rs` 传输、协议解码、业务聚合混在一起，只能整体 mock。
- **P5** 没有可执行的边界检查；“纯领域不依赖 Rune”目前只靠自觉。

### 2.3 必须保留的设计

- 纯 `view`：不读盘、不联网、不读时钟、不加锁。
- 单一 `State` + `tick(clock, tx)`：可见变化才返回 `true`。
- 端口 trait（`Chain`、`Remote`、`Vault`、`SystemGate`）与平台后端分离。
- 稳定 `.key` / `test_id` / `role` / `label`；场景名集合以基线为准；9 个语言目录。
- `#![deny(unsafe_code)]`；平台 unsafe 例外仅限已登记的四类文件。
- `./dev.sh --check`、`scripts/check-keys.py`、每个界面一个场景。

---

## 3. 目标架构

### 3.1 分层

```
组合根 (lib.rs)          只认识 AppSpec / start / SCENES
   │
   ├── app/              用例与状态机：屏幕切换、表单、worker 事件、tick
   │      │
   │      ├── domain/    纯领域：金额、地址、EVM、备份格式、QR、链类型、D1 行编解码
   │      └── platform/  OS 能力：gate / camera / vault 后端
   │
   └── ui/               纯视图：kit（设计系统）+ chrome（应用外壳）+ screens（按功能）
```

### 3.2 目录树（目标形态）

```
src/
  lib.rs                     # 组合根：mod 声明、poll、start()、SCENES 注册（< 200 行）
  view.rs                    # 唯一 view（位置不变）
  theme.rs                   # 设计令牌（位置不变；app、ui、tests 都读它）
  scenes/                    # 场景夹具（无生产逻辑）
    mod.rs                   # SCENES 表 + scene_wallets/SCENE_* 公共夹具
    lock.rs setup.rs list.rs create.rs home.rs send.rs backup.rs settings.rs locales.rs
  app/
    mod.rs                   # Screen/Menu/State/Default、通用访问器、tick 的调度壳
    tick.rs                  # tick 本体：时间、通道读取、按功能分发
    lock.rs setup.rs list.rs create.rs home.rs send.rs scan.rs
    backup.rs password.rs settings.rs wallets.rs
    persist.rs               # 有序写入 worker
    sync.rs                  # 刷新 / 历史分页 / 回执轮询
  domain/
    mod.rs
    model.rs amounts.rs evm.rs qr.rs backup.rs
    chain/{mod.rs,rpc.rs,types.rs,activity.rs}
    cloud/{mod.rs,d1.rs,rows.rs}
    ports.rs                 # Chain/Remote/Vault/Gate trait（可从各模块再导出）
  ui/
    kit/
      mod.rs                 # pub use，保持旧路径可用
      typography.rs controls.rs layout.rs chips.rs qr.rs feedback.rs overlay.rs
    chrome.rs                # titlebar/header/bottom_menu/frame/screen/swipe_back
    screens/
      home/{mod.rs,balance.rs,activity.rs,receive.rs,history.rs,detail.rs,send.rs}
      list.rs lock.rs setup.rs create.rs backup.rs settings.rs password.rs guide.rs scan.rs
    icons.rs
    mod.rs                   # 再导出层：pub mod kit; pub mod chrome; pub mod screens; …
  platform/                  # 可选，最后做；不做就保持 gate/ camera/ keystore/ 现状
    gate/ camera/ keystore/
  tests/                     # cfg(test)：rt 驱动、按功能分文件
    testkit.rs list.rs home.rs send.rs backup.rs setup.rs settings.rs layout.rs scenes.rs
  # 位置不变、不进上面任何新目录：i18n.rs seal.rs pepper.rs prefs.rs store.rs scan.rs
  # list_order.rs（13 行）、android_jni.rs、main.rs
```

> 说明：`app/` 与 `ui/screens/` 使用同一组功能名，读代码时左右手能对上。`domain/` 与 `platform/` 的移动是第 4 阶段；前 3 阶段先不搬。这棵树只列**会移动或新增**的文件，其余文件位置不变（上面最后两行就是完整的"不动"清单）。三个同名模块各有职责，别合并：`src/scan.rs` 是扫描会话状态，`app/scan.rs` 是它的 handler，`ui/screens/scan.rs` 是界面。

### 3.3 边界规则

| 规则 | 检查方式 |
|---|---|
| `domain/**` 无 `rune::`、无 `#[cfg(target_os`、无 `ureq`、无 `std::fs` | `scripts/check-arch.py` |
| `ui/**` 无 `std::fs`、`ureq`、`keyring`、`std::env` | `scripts/check-arch.py` |
| `view` 无 `println!`、`sleep`、`Instant::now`、`thread::` | `scripts/check-arch.py`（grep 级） |
| `app/**` 不出现 `rune::El` / `TextStyle` 等视图类型 | 人工 review + `rg` 检查 |
| 平台类型只出现在 `platform/**` | 现有 `#[cfg]` 复核 |

第 4 阶段落地该脚本，并接到 `./dev.sh --check`（AGENTS.md 同步改为四道门禁）。脚本要忽略注释行，并在必要时按文件给 allowlist：`domain/backup.rs` 只放纯格式，`src/backup.rs` 的写盘不进 domain；`src/store.rs` 整个留在原地（它的 `std::fs` 是 Android 数据目录）。

### 3.4 文件预算

- `lib.rs` ≤ 200 行。
- `app/mod.rs` ≤ 550 行（只放定义、访问器和 tick 的调度壳），`app/tick.rs` ≤ 400 行。
- `app/<feature>.rs` 150–500 行；超过 500 先找第二接缝。
- `ui/screens/<screen>.rs` 150–450 行。
- `ui/kit/*.rs` ≤ 400 行。
- `domain/*.rs` ≤ 600 行。
- 测试文件 ≤ 600 行；超出按行为分组再拆。
- 预算不是硬失败，是“为什么这么大”的提醒。

---

## 4. 执行前置（Preconditions）

### 4.1 先处理并发（每次开工都重查，不要照抄快照）

这一节写的是**修订时**的状态，不是永远的事实。每阶段开始前都跑一遍：

```powershell
git status --short
git log --oneline -3
Get-CimInstance Win32_Process | Where-Object {
  $_.CommandLine -match 'dev\.sh|cargo-watch|cargo (run|build|check|test)|rune dev|polygon-wallet'
} | Select-Object ProcessId,ParentProcessId,Name,CommandLine
```

修订时的快照（2026-12-07）：HEAD 是 `3d1e750`，但工作区里正躺着另一个会话的未提交改动
（9 个语言目录 + `app.rs`/`lib.rs`/`model.rs`/`prefs.rs`/`settings.rs`/`view.rs`，一个正在加的
新设置）。所以这不是"等它提交完就安全"，而是"它随时会回来"——你开工时读到的 HEAD 和工作区，
可能和这份文档写作时完全不同。这也是阶段 0 必须重取基线、不能复制文档里数字的原因。

开工条件（全部满足才动手）：

- `git status --short` 里只有你自己知道的改动（或干净）；
- 进程表里本项目的 `cargo-watch` / `polygon-wallet` 只有你自己起的那一份；
- `cargo check --all-targets && cargo test` 在**当前 HEAD** 上绿；
- `cargo run -- --list-scenes` 的数量与阶段 0 记录的一致（写作时 62），平板新增的断言
  （`a_phone_stretches…`、`a_tablet_dialog…`）在基线里通过。

`src/lib.rs` 里窗口 `min_size` 的改动只影响原生窗口：无头 `--snap`/`--tree` 不读窗口选项，
移动端也忽略它，所以它不影响本方案的基线对照。

### 4.2 分支与回滚点

```powershell
git tag pre-refactor
git switch -c refactor/stage-1-scenes-and-tests
```

- 在本目录直接开分支，不要另建 worktree：`Cargo.toml` 用相对路径 `../rune`，worktree 必须正好落在 `D:\web\wallet-*` 才是 `D:\web\rune` 的兄弟目录；否则要重建整个 Rune，得不偿失。
- **每个阶段一条短分支，验收后合回 `main`，再开下一条**（`refactor/stage-1-scenes-and-tests`、
  `refactor/stage-2-ui`、…）。不要把十几个提交挂在一条长分支上挂 4–7 天：AGENTS.md
  "并发与冲突"讲的就是这种局面，而本仓库现在确实有第二个写者。
- 每条阶段分支内部再按功能拆提交；出问题 `git revert` 单个提交即可，不 reset、不 stash 别人的工作。
- 阶段的验收（§6.2）必须在合回 `main` 之前跑完，否则下一阶段是在未验证的基线上开工。
- 若确实要并行，worktree 只能建在 `D:\web\` 下（如 `D:\web\wallet-refactor`），并接受首次全量编译。

### 4.3 运行环境

- **关掉正在运行的钱包窗口**（会锁 `target/debug/polygon-wallet.exe`）；不要杀别人的 watcher 守望进程，只暂停本次重构自己的 `./dev.sh`。
- 重构期间用 `./dev.sh --check` 手动跑门禁，不依赖保存触发重建。
- 确认 `rune dev` 热补丁范围仍是 `src/view.rs`、`src/ui/**/*.rs`；第 2 阶段移动 UI 文件后第一次会强制重建一次，属预期。第 3 阶段完成后把 `src/app/**/*.rs` 加进 `rune.toml` 的 `patch`（见附录 D），否则改一个 handler 仍然整机重建。

### 4.4 基线数据（阶段 0）

先构建一次，然后直接跑二进制，避免 cargo 噪声：

```powershell
cargo build
New-Item -ItemType Directory -Force C:\tmp\wallet-refactor\before | Out-Null
$scenes = .\target\debug\polygon-wallet.exe --list-scenes
$scenes | Set-Content C:\tmp\wallet-refactor\before\scenes.txt
foreach ($s in $scenes) {
  .\target\debug\polygon-wallet.exe --scene $s --settle --tree "C:\tmp\wallet-refactor\before\$s.json"
  .\target\debug\polygon-wallet.exe --scene $s --settle --scale 2 --snap "C:\tmp\wallet-refactor\before\$s.png"
}
```

平板/横屏另取三个代表场景（`list`、`home`、`settings-app`）。注意：在 Windows/macOS 上 `--size 768x1024` 仍会画桌面标题栏（`App::titlebar` 提供 chrome insets），它验证的是“视口变宽”而不是平板布局；真正的平板布局要在 Linux/Android 上用同样的参数核对。无论哪种，重构前后的输出必须一致：

```powershell
foreach ($s in 'list','home','settings-app') {
  .\target\debug\polygon-wallet.exe --scene $s --settle --size 768x1024 --tree "C:\tmp\wallet-refactor\before\$s.tablet.json"
  .\target\debug\polygon-wallet.exe --scene $s --settle --size 844x390 --tree "C:\tmp\wallet-refactor\before\$s.landscape.json"
}
```

记录：场景数与测试数（写作时 62 / 172）、`--tree` 的 key 集合、PNG 像素。基线目录不要提交。

`--tree` 里有 `loopPhase`（`list-loading` 场景带 `.looping(..)` 进度条动画）和 `cursor`，
它们随帧变化；对照时屏蔽这两个字段，只比 `path`/`key`/`testId`/`role`/`label`/`text`/`rect`。
PNG 比**解码后的像素**（`compare -metric AE`），不比文件哈希。

---

## 5. 阶段任务

### 阶段 0：基线与门禁（0.5 天）

**步骤**

1. 完成 §4.1–4.4。
2. 记录 `cargo test --no-run` 的冷启动耗时和 `cargo test` 的热运行耗时，作为第 5 阶段的决策依据。
3. 写一个对照脚本 `scripts/refactor-parity.ps1`（不提交，或提交到 `scripts/` 并在完成后删除）：
   - 输入两个目录（before/after），逐场景比较 `--tree` JSON，**屏蔽 `loopPhase` 和 `cursor`** 后再比；
   - PNG 比解码后的像素（ImageMagick `compare -metric AE`，或解码后逐字节比），不比文件哈希；
   - 输出差异清单，非零退出。
4. 提交：`chore: record the refactor baseline`（只提交脚本；基线产物不进仓库）。

**退出条件**：分支干净、基线绿、对照脚本能复现“0 差异”。

---

### 阶段 1：`lib.rs` → `scenes/` + `tests/`（1 天）

**目标**：`lib.rs` 只留 crate 文档、`mod` 声明、`poll`、`start`、`SCENES` 注册。

**搬迁表**

| 现在 | 去向 | 内容 |
|---|---|---|
| `lib.rs` 开头到 `const SCENES` 之前 | `lib.rs` | 模块声明、`poll`、`start` |
| `const SCENES` 到 `#[cfg(test)]` 之前 | `scenes/` | 62 个场景 + 公共夹具 |
| `#[cfg(test)] mod tests` 之后 | `tests/` | 81 个测试 + 助手 |

场景文件分配（写作时的 62 个；并发新增的场景按前缀归位）：

| 文件 | 场景 |
|---|---|
| `scenes/list.rs` | 9 个 `list*` |
| `scenes/lock.rs` | 4 个 `lock*` |
| `scenes/setup.rs` | 5 个 `setup*` + `setup-ru`/`setup-hi`/`setup-hi-password` |
| `scenes/create.rs` | `create-name`、`create-name-working` |
| `scenes/home.rs` | `home*`（5）、`history*`（4）、`tx-detail*`（3）、`receive`、`home-rename`/`home-remove`/`home-remove-error` |
| `scenes/send.rs` | 6 个 `send*` + `scan` |
| `scenes/backup.rs` | 8 个 `backup*` |
| `scenes/settings.rs` | `settings-app`、`password-change`、3 个 `guide*` |
| `scenes/locales.rs` | `zh-cn`、`ru`、`hi` |

**测试拆分**

- `tests/testkit.rs`：`rt`、`settle`、`advance`、`tap`、`type_into`、`swipe`、`swipe_touch`、`bind_password`、`install_key`、`wait_send`、`wait_create`，以及 `qr_png` 等纯助手。
- 功能测试：`tests/list.rs`、`home.rs`、`create.rs`、`send.rs`、`backup.rs`、`password.rs`、`settings.rs`、`setup.rs`、`layout.rs`、`scenes.rs`（映射见附录 B）。
- 为什么放在 `src/tests/` 而不是各模块内：这些测试驱动整个 App（输入 → 状态 → 呈现几何），属于集成级，不是单模块单元测试；放在界面模块里反而要 `pub(crate)` 暴露内部实现。

**步骤**

1. `git mv` 不适用（文件是新建的）；用 `write` 建新文件，从 `lib.rs` 原样剪切。
2. `tests/mod.rs` 用 `#[cfg(test)]` 汇总子模块；`lib.rs` 只保留 `#[cfg(test)] mod tests;`。
3. `SCENES` 在 `scenes/mod.rs` 汇总，`lib.rs` 通过 `use` 引用；场景函数保持原签名。
4. `SCENES` 和 62 个场景函数都要改成 `pub(crate)`（现在它们在 crate 根部是私有的）；只改可见性，不改签名。
5. 每完成一个文件跑 `cargo check --all-targets`；全部完成后 `cargo test`。

**验证**

- 场景数与测试数与基线一致（写作时 62 / 172）且全绿；`--tree` 屏蔽 `loopPhase`/`cursor` 后与基线逐字段一致。
- `cargo run -- --list-scenes` 与基线 `scenes.txt` 顺序一致。

**提交**

1. `refactor: move scene fixtures out of lib.rs`
2. `refactor: move the headless test suite into src/tests`

**退出条件**：`lib.rs` ≤ 200 行；无内容改动，只有移动。

---

### 阶段 2：`ui` 分层（1–1.5 天）

**目标**：设计系统、应用外壳、屏幕三层分开；调用点尽量不变。

**2a. `ui/mod.rs` → `ui/kit/` + `ui/chrome.rs`**

| 去向 | 内容 |
|---|---|
| `ui/kit/typography.rs` | `TITLE`…`MONO` 等文字样式 |
| `ui/kit/layout.rs` | `section`、`section_row`、`body`、`footer`、`actions`、`card`、`tap_card`、`divider`、`empty` |
| `ui/kit/controls.rs` | `primary*`、`secondary*`、`danger_tx`、`nav_row_tx`、`labelled`、`input*`、`ack` |
| `ui/kit/chips.rs` | `network_pill`、`address_chip`、`hash_chip`、`copy_chip`、`secret_value` |
| `ui/kit/qr.rs` | `QrCells`、`qr_cells`、`qr` |
| `ui/kit/feedback.rs` | `notice`、`toast` |
| `ui/kit/overlay.rs` | `sheet`、`dialog` |
| `ui/chrome.rs` | `titlebar`、`window_button`、`header`、`bottom_menu`、`menu_button`、`frame`、`screen`、`swipe_back`、`gate_screen`、`PHONE` |

- `ui/kit/mod.rs` 只做 `pub use`，让 `ui::primary(...)` 等现有路径继续可用；不要一次性改几百个调用点。
- `ui/mod.rs` 变成 `pub mod kit; pub mod chrome; pub mod screens; ...` 的再导出层。
- `pub use` 只能再导出 `pub` 项。`ui/mod.rs` 里的 `window_button` / `menu_button` 是私有
  helper，和它们唯一的调用者一起搬进 `chrome.rs`，不要出现在再导出里；跨文件要用的 helper
  写成 `pub(super)`，否则 `cargo check` 会报 private item。
- `src/theme.rs` 不搬。它是 app、ui、tests 共用的设计令牌，放进 `ui/` 只会让所有
  `crate::theme` 变成 `crate::ui::theme`，零收益。

**2b. `ui/home.rs` → `ui/screens/home/`**

| 去向 | 内容 |
|---|---|
| `mod.rs` | `home`、`rename_dialog` |
| `balance.rs` | `balance_card`、`asset_row`、`backup_prompt_card`、`action_row` |
| `receive.rs` | `receive` |
| `activity.rs` | `activity_header`、`tx_row`、`activity_card`、`history_list`、`history`、`home_tx_key`、`history_tx_key`、`pager_note` |
| `detail.rs` | `tx_detail`、`detail_field`、`format_time`、`local_datetime`、`signed_amount` |
| `send.rs` | `send`、`max_button`、`scan_icon`、`info_row`、`text_row`、`asset_picker`、`signing_track` |

- `ui/mod.rs` 保留 `pub use screens::home;`，`view.rs` 的 `home::home` 路径不变。
- 不重命名任何 `.key`、`.test_id`、`.role`、`.label`。

**验证**

- `cargo check --all-targets`、`cargo test`、`python3 scripts/check-keys.py`。
- 场景树（数量与基线一致）屏蔽 `loopPhase`/`cursor` 后一致；重点看 `home`、`send`、`settings-app` 的 PNG。
- `src/theme.rs` 不动，`ui/` 里不出现 `theme.rs`。
- 浅色/深色各抽 3 个场景（`--theme light`）。

**提交**

1. `refactor: split the UI kit out of ui/mod.rs`
2. `refactor: split ui/chrome from the kit`
3. `refactor: split the wallet screens out of ui/home.rs`

**退出条件**：`ui/mod.rs` ≤ 150 行；`ui/home.rs` 不存在；无 key 变化。

---

### 阶段 3：`app.rs` 按功能切（2 天）

**目标**：`app/mod.rs` 只保留 `Screen`、`Menu`、`State`、`Default`、通用访问器；`tick` 本体进 `app/tick.rs`；功能代码各自成文件。

**顺序（先数据、后行为，逐功能提交）**

1. **纯类型先行**：把各功能的表单、阶段枚举、worker 事件枚举搬到 `app/<feature>.rs`，先只移动定义，`mod.rs` 用 `pub use` 再导出。
2. **一个功能一次**：搬 `impl State` 方法，保持方法名；`mod.rs` 不写 `pub use`（方法天然可见）。
   私有 helper 搬进子模块后至少 `pub(super)`（`tick` 在父模块里调它们），被兄弟功能模块调用的用
   `pub(crate)`。这是唯一必须顺手改的可见性，其余不要扩大公开面。
3. **最后搬 `tick`**：把每个 `apply_*_event` 留在功能文件，`tick` 本体移进 `app/tick.rs`，只负责
   时间、通道读取和分发。这一步最后一个提交，因为它是唯一同时碰到所有功能的地方。

**归位表（行号见附录 C）**

| 模块 | 类型 / 方法 |
|---|---|
| `app/mod.rs` | `Screen`、`Menu`、`State`、`Default`、`wallet`/`wallet_mut`/`balance`/`menu`/`press_menu`/`show_menu`/`back` |
| `app/tick.rs` | `tick`：时间、`Latest` 读取、按功能分发到各 `apply_*`；只做调度，不含业务 |
| `app/lock.rs` | `LockStage`、`LockState`、`LockEvent`；`locked`、`begin_unlock`、`retry_unlock`、`spawn_gate`、`apply_lock_event`、`finish_unlock`、`open_gate_settings`、`unlock_with_password`、`clear_lock_password` |
| `app/setup.rs` | `SetupForm/SetupStep/SetupPassword/SetupEvent`；`continue_to_setup`、`check_setup`、`resume_setup`、`ensure_generated_password`、`refresh_generated_password`、`attach_remote`、`load_wallets`、`apply_load_event`、`after_ready`、`setup_back`、`set_setup_mode`、`toggle_saved`、`setup_next`、`setup_begin`、`apply_setup_event`、`clear_setup`、`retry_cloud` |
| `app/list.rs` | `show_wallet_list`、`toggle_list_edit`、`open_wallet`、`sort_wallets`、`open_wallet_by_address`、`wallet_index`、`front_order`、`move_wallet`、`move_wallet_to_top`、`request_order_saves` |
| `app/create.rs` | `CreateForm`、`CreateEvent`；`start_create`、`reset_create`、`create_wallet`、`apply_create_event` |
| `app/home.rs` | `WalletDetail`、`HistoryState`、`HistoryResult`、`RefreshResult`；`open_receive`、`open_tx_detail`、`close_tx_detail`、`open_history`、`load_history_page` |
| `app/send.rs` | `SendStage`、`SendForm`、`SendEvent`、`SendJob`、`run_send`；`clear_send_form`、`open_send`、`send_problem`、`send_hint`、`gas_limit`、`fee`、`send_amount_raw`、`review_send`、`confirm_send`、`send_checking`、`start_receipt_check`、`check_receipt`、`apply_send_event` |
| `app/scan.rs` | `open_scan`、`retry_scan`、`request_scan_image`、`request_scan_image_bytes`、`scan_dialog_failed`、`scan_fail`、`apply_scan_text` |
| `app/backup.rs` | `BackupStage`、`BackupForm`、`BackupEvent`、`BackupFailure`；`open_backup` 起的整段备份流程、`apply_backup_event` |
| `app/password.rs` | `PasswordForm`、`PasswordEvent`；`open_password_change` 起的整段改密流程、`apply_password_event` |
| `app/settings.rs` | `UiLayout`、`LayoutField`；`open_app_settings`、`open_guide`、`set_layout`、`persist_prefs`、`show_toast`、`set_locale` |
| `app/wallets.rs` | `begin_rename`、`cancel_rename`、`commit_rename`、`open_remove`、`cancel_remove`、`clear_remove_password`、`remove_wallet` |
| `app/persist.rs` | `Persist`、`persist_worker`、`persist_channel`、`save_wallet_now`、`save_wallet_soon`、`wallet_named`、`delete_wallet_now`、`flush_persist` |
| `app/sync.rs` | `start_refresh` 及刷新/历史/回执的辅助函数（可与 home/send 再合并，按行数决定） |

**关键决策**

- **`State` 字段保持扁平**。不要把字段改成 `list: ListState`、`send: SendState`：那会重写数百个 `s.send.to` 之类的调用点，收益主要是形式。先拆行为，若未来出现第二个入口再评估。
- `State` 仍然只有一个；`impl State` 分散到多个文件是纯组织手段，不改变所有权或线程规则。
- 方法可见性：91 个给 view 用的已经是 `pub`，保持；52 个私有 helper 搬到子模块后至少 `pub(super)`，跨功能模块调用时用 `pub(crate)`。先搬定义、后搬方法，每次 `cargo check` 会当场报出漏掉的可见性。
- `tick` 的可见性行为不变：只有可见变化才返回 `true`。

**验证**

- 每个功能提交后：`cargo check --all-targets` + 该功能的测试子集。
- 阶段末：`cargo test` 全绿；`--tree` 全场景（屏蔽 `loopPhase`/`cursor`）一致；`scripts/check-keys.py`。
- 特别检查 worker：`tick` 分发顺序、`Latest` 语义、`tx.wake_at` 不变。

**提交**

按“`refactor: split app state for lock`”“…setup”“…list”“…send”“…backup”“…password”“…settings”“…persist” 逐条提交（8 条左右），最后一条是 `refactor: move the tick dispatch into app/tick.rs`。

**退出条件**：`app.rs` 不存在；`app/mod.rs` ≤ 550 行；`app/tick.rs` ≤ 400 行；单文件无 > 600 行者。

---

### 阶段 4：领域层与边界检查（1 天）

**4a. `chain.rs` → `domain/chain/`**

| 去向 | 内容 |
|---|---|
| `chain/mod.rs` | `Chain` trait、`Fees`、`Snapshot`、`Receipt`、`ActivityPage`、`ActivityCursor`、`ChainError`、再导出 |
| `chain/types.rs` | 上述数据类型与 `parse_quantity`、`parse_timestamp` |
| `chain/rpc.rs` | `LiveChain`、`RPC_URLS`、`impl Chain for LiveChain`、JSON-RPC 请求 |
| `chain/activity.rs` | `BLOCKSCOUT`、`parse_activity`、`parse_token_activity`、`page_path`、`sort_activity`、token 日志窗口 |
| `chain/fake.rs` | `FakeChain`（仅 `#[cfg(test)]` 或保持现状，二选一但不要两处） |

**4b. `remote.rs` → `domain/cloud/`**

| 去向 | 内容 |
|---|---|
| `cloud/mod.rs` | `Remote` trait、`RemoteError`、`open`、`discover`、`account_for`、`memory` 再导出 |
| `cloud/d1.rs` | `D1`、`API`、`TIMEOUT`、`impl Remote for D1` |
| `cloud/rows.rs` | `Row`、`DATABASE_NAME`、行映射与 SQL 参数 |
| `cloud/memory.rs` | `Memory`、`memory()`（测试后端） |

**4c. 纯领域文件跟着进 `domain/`**

| 现在 | 去向 | 备注 |
|---|---|---|
| `src/model.rs` | `domain/model.rs`（可再拆 `amounts.rs`） | 本来就没有 Rune 类型 |
| `src/evm.rs` / `src/qr.rs` | `domain/evm.rs` / `domain/qr.rs` | 同上 |
| `src/backup.rs` | 纯编码 → `domain/backup.rs`；`save`/`destination`/`suggested_dir`/`backup_dir` 与 `cfg(test)` 写入器留在 `src/backup.rs` | 让 domain 的 `std::fs` 规则成立 |
| `src/store.rs` | 不搬 | `data_dir` 是 Android 沙箱路径、`write_atomic` 是磁盘写入 |
| `src/keys.rs` | 不搬；超过 600 行再拆 `keys/{envelope,rows}.rs` | 它同时碰 Vault 和云端，不属于纯领域 |

**4d. `keys.rs` 可再分（可选）**

`keys/envelope.rs`（密码生成、bind/establish/change_password）与 `keys/rows.rs`（create/save/open/remove profile）。只有超过 600 行或需要独立测试时再做。

**4e. 边界检查**

- 新增 `scripts/check-arch.py`：
  - `src/domain/**`：禁止 `rune::`、`#[cfg(target_os`、`ureq`、`std::fs`、`std::process`。
  - `src/ui/**`：禁止 `std::fs`、`ureq`、`keyring`、`std::env`、`std::thread`。
  - `src/view.rs`：禁止 `println!`、`sleep`、`Instant::now`、`std::fs`。
  - 注释行不算（文档里解释"为什么不用 `std::fs`"是合法的）；命中时打印 `文件:行:片段`。
  - 文件行数超预算时输出 warning；`--strict` 时失败。
- 接入 `./dev.sh --check`（四道门禁），并更新 AGENTS.md。

**验证**

- `cargo test` 全绿；纯领域模块的测试不依赖窗口、网络或系统 vault（仍是同一个 test 进程，只驱动纯函数）。
- 全部场景树（屏蔽 `loopPhase`/`cursor`）一致。
- `python3 scripts/check-arch.py --strict` 通过。

**提交**

1. `refactor: move the pure domain files under src/domain`
2. `refactor: split the chain client by protocol layer`
3. `refactor: split the D1 client from row mapping`
4. `refactor: split the backup format from its destination`
5. `chore: guard the domain and view boundaries in CI`

---

### 阶段 5（可选）：抽 `wallet-core` crate

**只在满足以下任一条件时做（用阶段 0 记下的数字判断，不凭感觉）**

- `cargo test --no-run` 的冷启动超过 5 分钟，或改一个纯逻辑文件仍要等 Rune/GPU 栈重编译
  （日常最痛的那条）；或
- 领域层开始被 UI 细节污染，`check-arch.py` 的 allowlist 越写越长；或
- 有第二个 app 要复用金额/备份/QR 代码。

决策门：阶段 0 记录的热运行里，能被 `wallet-core` 覆盖的用例不足一半就先别拆——省下的
编译时间不够还债。

**做法**

```
D:\web\wallet\
  Cargo.toml                 # [workspace] members = [".", "crates/core"]
  crates/core/               # wallet-core：domain + ports，无 rune 依赖
  src/lib.rs                 # 依赖 wallet-core，保留 cdylib/rlib
```

- 只抽一个 crate，不拆 UI/app/platform。
- 先从 `model/amounts/evm/qr/backup` 开始；`chain`/`cloud` 依赖 `ureq`/`serde`，可留在 app 或一起抽，按依赖重量决定。
- Android `cdylib` 入口不动；`build.rs`、`locales`、`rune.toml` 留在 app crate。
- 抽完后 `cargo test -p wallet-core` 应能在不构建 Rune 的情况下通过。
- 这一步不做也行；前四阶段已经拿到 80% 的收益。

---

## 6. 验证协议

### 6.1 每个提交

```powershell
cargo check --all-targets
cargo test
python3 scripts/check-keys.py
git diff -M --stat
```

### 6.2 每个阶段末

```powershell
./dev.sh --check          # 或 脚本工具\启动钱包界面.cmd -Check
cargo run -- --list-scenes   # 数量与顺序都与基线一致（写作时 62）
```

再用 `scripts/refactor-parity.ps1` 对比：

- `--tree` JSON：屏蔽 `loopPhase` 和 `cursor` 后逐字段一致（key、role、testId、label、text、rect）。
- `--snap` PNG：解码后的像素一致（ImageMagick `compare -metric AE`），不比文件字节。
- 平板/横屏代表场景：`--size 768x1024`、`--size 844x390` 的树一致。Windows/macOS 上 `--size` 只是加宽视口并保留桌面标题栏，平板布局本身需要在 Linux/Android 上验证（见 §4.4）。

### 6.3 不允许的捷径

- 不为了让测试过而改断言、改 key、改文案。
- 不在同一个提交里既搬文件又改行为。
- 不删除测试；如果确实重复，先记录再单独提交。
- 不把 `#[ignore]` 当通过。

### 6.4 差异审查

- 纯移动提交应满足：`git show --stat` 的增删行大致相等，`git diff -M` 能识别为 rename。
- 对被移动的文件做抽样 diff：函数体内容应逐字相同（缩进可因模块层级变化）。
- 每个阶段结束后人工看 3 张关键截图：`home`、`send-review`、`settings-app`（浅色/深色各一遍）。

---

## 7. 风险登记

| 风险 | 概率 | 影响 | 缓解 |
|---|---|---|---|
| 与并发会话冲突 | 高 | 中 | 每阶段一条短分支、验收后立即合回；开工前查 `git status`/进程；不碰别人未提交的文件 |
| 相对路径 `../rune` 在 worktree 里失效 | 中 | 高 | 只在本目录开分支；worktree 必须建在 `D:\web\` 下 |
| 移动文件导致热补丁重建 | 高 | 低 | 一次性接受；阶段 2 完成后恢复 `rune dev`，阶段 3 后把 `app/**` 加进 `rune.toml` |
| `--tree` 意外变化（key/role） | 中 | 高 | 基线对照脚本；移动时禁止改属性 |
| 私有 helper 可见性/模块路径错误 | 中 | 低 | 搬定义时就给 `pub(super)`/`pub(crate)`；每步 `cargo check` |
| `tick` 分发顺序被改 | 中 | 高 | 阶段 3 最后搬 `tick`；对照 `tx.wake_at` 与 `Latest` 语义 |
| 文件拆太碎，反而难找 | 中 | 中 | 以“功能”为单位，不按类型切；保留 `pub use` 旧路径 |
| 范围蔓延，顺手改 UI | 高 | 中 | 本规划的非目标清单；review 只看移动 |
| 可选的第 5 阶段拖长工期 | 中 | 中 | 设决策门：没有测量收益就不做 |
| 基线数字随 HEAD 漂移（并发功能会新增场景/测试） | 高 | 中 | 阶段 0 重取基线；验收只认重取的数字，不认文档里的 62/172 |

**回滚**：`pre-refactor` 标签 + 每阶段一条短分支、分支内按提交回退；`git revert <commit>` 即可。不要 `reset --hard` 掉别人的改动。

---

## 8. 建议提交序列

1. `chore: add a scene-parity script for the refactor`
2. `refactor: move scene fixtures out of lib.rs`
3. `refactor: move the headless test suite into src/tests`
4. `refactor: split the UI kit out of ui/mod.rs`
5. `refactor: split ui/chrome from the kit`
6. `refactor: split the wallet screens out of ui/home.rs`
7. `refactor: split app state for lock and setup`
8. `refactor: split app state for the wallet list and create`
9. `refactor: split app state for home, history and scan`
10. `refactor: split app state for send`
11. `refactor: split app state for backup, password and settings`
12. `refactor: split app persistence from the state machine`
13. `refactor: move the tick dispatch into app/tick.rs`
14. `refactor: move the pure domain files under src/domain`
15. `refactor: split the chain client by protocol layer`
16. `refactor: split the D1 client from row mapping`
17. `refactor: split the backup format from its destination`
18. `chore: guard the domain and view boundaries`
19. `chore: extend the hot-patch globs to app/`
20. `docs: record the modular layout in AGENTS.md`

每个提交都应独立通过 `cargo check --all-targets`；第 2、3、6、10、13、17 条提交后跑一次全量测试。
第 1–6 条属阶段 1–2，7–13 属阶段 3，14–18 属阶段 4；每组在各自的 `refactor/stage-*` 分支上完成并合回 `main`，再开下一组。

---

## 9. 验收标准

- [ ] `src/lib.rs` ≤ 200 行，只含组合根。
- [ ] 没有 `src/app.rs`、`src/ui/home.rs`；`app/mod.rs` ≤ 550 行、`app/tick.rs` ≤ 400 行、`ui/mod.rs` ≤ 150 行。
- [ ] 生产文件 ≤ 500 行（例外需在 AGENTS.md 记录理由；`app/mod.rs` 和 `app/tick.rs` 是已记录的例外）。
- [ ] `src/domain/**` 只有纯逻辑，写盘与平台路径留在顶层（`src/backup.rs`、`src/store.rs`）。
- [ ] 场景全部渲染，数量与名字都与阶段 0 的基线一致（写作时 62）。
- [ ] 测试全部通过，数量与基线一致（写作时 172），无新增 `#[ignore]`。
- [ ] 全场景 `--tree` 屏蔽 `loopPhase`/`cursor` 后与基线逐字段一致；关键截图解码后像素一致。
- [ ] `python3 scripts/check-keys.py` 通过。
- [ ] `scripts/check-arch.py --strict` 通过。
- [ ] `./dev.sh --check` 四道门禁通过。
- [ ] `AGENTS.md` 的 Shape、Layout、Commands 已按新目录更新。
- [ ] 没有顺手改文案、密钥格式、SQL、场景名或 `.key`。

---

## 附录 A：文件搬迁总表

| 现在 | 目标 |
|---|---|
| `src/lib.rs`（场景） | `src/scenes/*.rs` |
| `src/lib.rs`（测试） | `src/tests/*.rs` + `src/tests/testkit.rs` |
| `src/app.rs` | `src/app/{mod,tick,lock,setup,list,create,home,send,scan,backup,password,settings,wallets,persist,sync}.rs` |
| `src/ui/mod.rs` | `src/ui/kit/*` + `src/ui/chrome.rs` + 再导出 |
| `src/ui/home.rs` | `src/ui/screens/home/*` |
| `src/chain.rs` | `src/domain/chain/{mod,types,rpc,activity,fake}.rs` |
| `src/remote.rs` | `src/domain/cloud/{mod,d1,rows,memory}.rs` |
| `src/model.rs` | `src/domain/model.rs`（可再拆 `amounts.rs`） |
| `src/evm.rs` / `qr.rs` | `src/domain/` 下同名文件 |
| `src/backup.rs` | 纯编码 → `src/domain/backup.rs`；写盘与路径留在 `src/backup.rs` |
| `src/store.rs` | 不搬（`data_dir` 是 Android 路径，`write_atomic` 是磁盘写入） |
| `src/theme.rs` | 不搬（app/ui/tests 共用的设计令牌） |
| `src/keys.rs` | 先保留；超过 600 行再拆 `keys/{envelope,rows}.rs` |
| `src/keystore.rs` / `gate/` / `camera/` | `src/platform/` 下对应模块（可选，最后做） |

## 附录 B：`lib.rs` 测试归位表

> 归位以测试内容为准，下表是建议落点；搬之前先读断言，别只看名字。助手函数放 `tests/testkit.rs`：`rt`、`settle`、`advance`、`tap`、`type_into`、`swipe`、`swipe_touch`、`bind_password`、`install_key`、`wait_send`、`wait_create`、`qr_png`、`funded_review`、`backup_state`、`tight_gas_send`。

| 目标文件 | 测试 |
|---|---|
| `tests/layout.rs` | `every_wallet_card_stays_within_the_phone`、`the_desktop_titlebar_sits_above_the_fixed_phone_frame`、`a_phone_stretches_and_a_tablet_keeps_the_fixed_width_column`、`a_tablet_dialog_covers_the_column_not_the_slab`、`a_dialog_scrim_covers_the_desktop_titlebar` |
| `tests/list.rs` | `a_fresh_app_starts_with_an_empty_wallet_list`、`the_entry_strip_starts_with_new_and_gives_the_rest_to_search`、`the_empty_list_keeps_the_same_entry_strip`、`the_edit_mode_list_scrolls_with_the_wheel`、`the_wallet_list_scrolls_up_to_the_bottom_menu`、`the_reorder_controls_stay_hidden_until_the_edit_button`、`the_move_to_top_button_takes_a_wallet_to_the_first_slot`、`the_search_filters_the_list_by_name_or_address`、`dragging_a_card_rewrites_the_saved_order`、`a_reorder_is_written_to_the_cloud_rows`、`the_empty_list_waits_for_the_cloud_read_to_answer`、`the_entry_action_sits_above_the_wallet_cards`、`tapping_the_active_menu_entry_raises_that_page_to_the_top`、`tapping_a_card_opens_that_wallet_without_asking_for_anything`、`the_wallet_entries_return_to_the_wallet_list` |
| `tests/home.rs` | `the_wallet_detail_lists_the_three_balances_in_one_card`、`a_dust_token_balance_is_shown_instead_of_zero`、`the_send_page_has_a_back_button_instead_of_a_tab`、`viewing_the_wallet_and_receive_needs_no_confirmation`、`the_receive_page_shows_the_whole_address_as_one_line`、`a_rightward_swipe_is_the_back_button_on_receive_and_send`、`the_receive_qr_encodes_the_account_address`、`the_detail_page_keeps_remove_reachable_after_scrolling`、`the_last_card_keeps_a_gap_above_the_bottom_menu_when_scrolled_down`、`the_home_activity_see_all_opens_history`、`tapping_a_transfer_opens_the_detail_dialog_centred_at_ninety_percent_width`、`the_edit_button_opens_the_rename_dialog_in_the_transfer_detail_panel`、`history_loads_older_pages_until_the_cursor_is_exhausted` |
| `tests/create.rs` | `naming_the_wallet_creates_it_and_opens_it`、`a_new_wallet_asks_for_a_backup_and_can_be_left_for_later`、`backing_up_from_the_prompt_clears_it`、`a_created_wallet_lands_first_and_opens`、`a_wallet_created_end_to_end_lands_in_the_vault_and_the_cloud`、`a_text_field_takes_typing_and_the_button_follows` |
| `tests/send.rs` | `the_send_flow_needs_a_valid_address_and_a_balance`、`the_max_button_is_a_trailing_accessory_of_the_amount_field`、`the_send_screen_opens_the_scanner_and_a_scanned_address_fills_the_recipient`、`an_image_with_an_address_qr_fills_the_recipient`、`a_send_without_a_key_stops_before_broadcast`、`a_send_asks_the_system_gate_before_it_signs`、`a_target_without_a_system_gate_still_signs`、`the_review_shows_the_recipient_in_full_and_names_the_sender`、`a_signed_send_reaches_sent_with_a_fake_chain`、`an_untouched_send_form_does_not_open_with_an_error`、`a_reverted_transfer_is_not_kept_as_activity`、`a_sent_transfer_can_be_rechecked_for_its_receipt`、`opening_a_pending_transfer_checks_its_receipt`、`a_receipt_marks_the_row_without_the_send_form`、`a_send_reserves_the_chain_gas_estimate`、`a_send_falls_back_when_the_gas_estimate_fails` |
| `tests/backup.rs` | `the_backup_warning_gates_both_methods`、`the_backup_qr_shows_the_vault_key_and_forgets_it_on_exit`、`the_test_build_has_no_backup_destination`、`the_save_dialog_chooses_where_the_encrypted_file_goes`、`cancelling_the_save_dialog_writes_nothing_and_keeps_the_form` |
| `tests/password.rs` | `the_password_screen_changes_the_app_password` |
| `tests/settings.rs` | `the_language_picker_is_a_three_column_grid`、`switching_language_redraws_the_same_screen`、`the_settings_block_moves_the_bottom_bar`、`stored_settings_apply_at_launch_and_are_clamped`、`settings_keep_language_interface_and_about_only`、`the_about_card_opens_the_wallet_guide` |
| `tests/wallets.rs` | `removing_a_wallet_leaves_the_others`、`removing_a_wallet_needs_the_wallet_password`、`the_remove_confirmation_is_a_sheet_and_nothing_is_deleted_before_it` |
| `tests/setup.rs` | `a_rejected_token_reopens_the_cloud_step_instead_of_retrying_forever`、`a_setup_that_stopped_after_the_password_resumes_at_the_token_step`、`a_launch_that_lost_the_database_ids_keeps_the_password_it_has`、`the_setup_gate_owns_a_device_without_both_secrets`、`the_account_field_only_appears_when_the_token_cannot_name_one`、`the_setup_gate_requires_the_password_to_be_written_down`、`a_cloud_failure_offers_a_retry_instead_of_an_empty_list`、`the_keystore_is_the_only_key_store`、`a_launch_waits_for_the_system_gate`、`an_unsupported_gate_falls_back_to_the_app_password` |
| `tests/scenes.rs` | `every_screen_has_a_scene_that_renders` |

## 附录 C：`app.rs` 方法归位（`ae9d9af` 行号，仅作定位）

| 模块 | 行号区段 |
|---|---|
| 通用访问器 / 菜单 / 返回 | 791–833、971–1027 |
| 钱包列表 / 排序 / 拖拽 | 857–970 |
| 创建 | 1028–1039、2054–2133 |
| 首页 / 历史 / 详情 | 1040、1846–1902、2590–2626 |
| 发送 / 扫描 / 回执 | 1903–1979、2134–2395、3042–3153 |
| 备份 | 1048–1256 |
| 密码 | 1257–1363 |
| 锁 / 解锁 | 1364–1485 |
| 设置 / 引导 / 偏好 | 1486–1845、1980–2053 |
| 重命名 / 删除 | 2396–2495 |
| 持久化 | 504–565、2496–2589 |
| `tick` → `app/tick.rs` | 2627–2996 |

> 行号会在阶段 1–2 后漂移；以函数名为准，行号只用来估算批次大小。

## 附录 D：需要同步更新的规则/文档

- `AGENTS.md`：
  - **Shape** 目录树换成新布局（含 `app/tick.rs`、`scenes/`、`tests/`、`domain/`，并保留 `theme.rs`、`store.rs` 在原位）；
  - “`src/ui/*.rs` one file per screen group”改为 `ui/screens/*`；
  - **Commands** 的 `--check` 增加 `check-arch.py`（四道门禁）；
  - 增加“文件预算”“domain 边界”两条规则，并在 **Layout**/**Views** 里点名 `theme.rs` 不进 `ui/`；
  - **Learnings** 记录“按功能拆 app 而非按类型”“`impl State` 分散到子模块时私有 helper 至少 `pub(super)`”两条（实现时确认后写）。
- `rune.toml`：`patch` 现在只覆盖 `src/view.rs`、`src/ui/**/*.rs`。第 3 阶段完成后把
  `src/app/**/*.rs` 加进去——handler 的函数体是热补丁最值钱的部分，不加等于把 `app.rs` 时代
  "改行为就整机重建"原样保留下来。
- `scripts/check-keys.py`：不受影响（只扫 `t!`/catalog）。
- 本规划文档：完成后在末尾追加“As built”一节，记录实际目录与偏差。

---

## 修订记录

2026-12-07 按评审修正（未改变方案的方向与阶段划分）：

1. **并发前提不再写成一次性阻塞**：改为每次开工重查，并记录修订期间确实有第二个写者在往里加功能。
2. **目标树补全并降级为“只列移动/新增”**：`theme.rs`、`store.rs`、`i18n.rs`、`seal.rs`、`pepper.rs`、`prefs.rs`、`scan.rs`、`list_order.rs` 明确留在原位；三个 `scan` 模块的职责写清楚。
3. **domain 边界与 `backup.rs`/`store.rs` 的 `std::fs` 冲突已解决**：纯编码进 `domain/`，写盘与 Android 路径留在顶层，规则与搬迁表一致。
4. **`tick` 单独成 `app/tick.rs`**：`app/mod.rs` 的预算从 500 调到 550，`tick.rs` 400，验收数据现在算得出来。
5. **parity 协议可执行**：屏蔽 `loopPhase`/`cursor`，PNG 比解码像素；同时把基线数量改成“以阶段 0 重取为准”。
6. **私有 helper 可见性、`pub use` 限制、`rune.toml` 的 `app/**` 热补丁**写进了对应阶段；工期从 3–5 天改为 4–7 天；每阶段一条短分支而不是一条长分支。
