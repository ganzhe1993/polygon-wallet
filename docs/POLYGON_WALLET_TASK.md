# Polygon 单签钱包开发任务

## 0. 现状说明与文档约定

- 本文是产品功能设计与规格。**当前构建**：`Polygon Wallet` 0.2.0（`model::APP_VERSION`），桌面端与 Android 已接入真实钥匙串、secp256k1 地址派生、EIP-1559 签名、Polygon JSON-RPC 读取和广播；公开钱包记录保存在应用数据目录，私钥只在平台钥匙存储。
- 真实能力分在三层：`src/keystore.rs`（唯一钥匙存储）、`src/evm.rs`（地址、RLP、签名）、`src/chain.rs`（RPC、活动、gas 估算、广播、回执）。场景只使用内存中的中性占位账户，不保存、不进入产品数据。
- 诚实性：仍接线不全的地方会明确说明——iOS 还没有应用入口；没有索引器时活动只来自最近区块的 ERC-20 日志和本地记录；网络不可用时保存的余额继续显示，并提示无法刷新。
- 界面与本文冲突时，以本文 + `docs/ui.md` 为准并修正界面；行为 / key / 文案变更须在同一变更中同步更新 `docs/ui.md` 与本文（AGENTS.md）。页面级细节（key、文案 key、scene、state machine）的唯一真源是 `docs/ui.md` 与 `src/`。

### 0.1 核心安全边界

本项目是**单签钱包**，不是多签，也不是"一台设备 + 一个云端签名服务"：

- **一把私钥，一个 EOA 地址**。钱包就是 Polygon 上的一个普通账户，没有 Safe 合约、没有 owner 列表、没有 threshold。
- **私钥只以加密记录形式存系统钥匙串**。按平台使用 Secret Service（Linux）、Keychain（macOS/iOS）、Credential Manager（Windows）、Android Keystore。正常路径**不写文件、不写应用目录、不上传云端、不导出明文**；只有用户在备份页主动发起的导出会显示明文二维码，或写出标准 keystore 文件（见 §4.4）。
- **一个应用密码保护所有钱包**。创建钱包时设置，转账、显示私钥二维码、生成备份时输入；密码通过 Argon2id 派生密钥、加密随机主密钥，主密钥再加密每个私钥记录。应用不保存密码。忘记密码无法恢复。修改密码只重新封装主密钥，旧备份仍使用旧密码。
- **没有中继、没有 Cloudflare/R2、应用不上传备份**。不依赖任何后端即可收发；备份文件只写到本机，由用户自己决定是否上传到自己的云盘。大额安全需求由用户自己用多设备/多签软件解决，本项目不提供伪多签。
- **只连 Polygon 主网**（chainId 137），不提供测试网、网络切换或第二套链配置。
- **同一环境不保存两把私钥**：一个 EOA 一把钥匙；多钱包时每个地址一条独立的加密记录，私钥互不派生。

## 1. 项目目标

用纯 Rust 开发一个 Polygon PoS 单签钱包，具备以下特征：

- 只支持单签 EOA，不支持多签，不提供"再加一个设备/云端签名"的分支。
- 创建钱包时应用生成私钥，用应用密码派生的主密钥加密后存入系统钥匙串；应用只持有公开地址、余额和交易记录。
- 转账：输入应用密码 → 构造 EIP-1559 交易 → 解密私钥并签名 → 广播 → 回执；签名后立即清除私钥。
- 资产支持 POL、USDT、USDC。
- 收款二维码显示 EOA 地址；复制地址走剪贴板。
- 备份页可把私钥显示为二维码供另一台设备导入，或用同一个应用密码写出标准 Ethereum keystore 文件；正常的创建/签名路径不经过备份页。
- 支持简体中文、英文、繁体中文、韩语、日语、俄语、西班牙语、葡萄牙语、印地语九种语言。
- UI 采用 Rune 框架，以手机 App 形态设计，桌面端窗口固定为手机尺寸并居中显示；桌面加应用自绘标题栏（仅最小化/关闭，不可最大化），手机保持 390×844。
- 跨平台：Windows、Linux、macOS、iOS、Android 都是一等目标；平台能力通过 trait / `#[cfg(..)]` 接缝隔离，共享路径不出现平台类型。

## 2. 技术栈与模块划分

**技术栈**：

- 语言：Rust，edition 2024，`#![deny(unsafe_code)]`；唯一例外是 `src/android_jni.rs` 的 JNI 桥。
- UI：Rune + rune-kit，纯视图（`view` 纯函数）；Rune 从固定 rev 的 git checkout 编译。
- 异步：后台工作用标准库线程 + `mpsc` 通道；`tick` 回收结果并安排下一次唤醒，空闲窗口不轮询网络。没有把 tokio 运行时带进共享路径。
- 链与密码学：`k256`（secp256k1 ECDSA 可恢复签名）、`sha3`（Keccak-256）、本地 RLP/EIP-1559 编码；`ureq` + rustls 访问 JSON-RPC。
- 密钥：`keyring-core` + 各平台 store（Linux Secret Service / macOS & iOS Keychain / Windows Credential Manager / Android Keystore）；签名时密钥短暂进入 zeroize 缓冲区，使用后立即清除。Android 的 Keystore 不能直接保存 secp256k1 密钥，因此由 Keystore 保管 AES 密钥、应用沙箱只存密文，`src/android_jni.rs` 提供 store 需要的 `Application` 上下文。
- 持久化：`directories` 定位应用数据目录，只保存公开钱包记录（地址、名称、缓存余额/活动），不含私钥。
- 没有中继、D1、R2、Worker 或任何云配置。

**依赖**（`Cargo.toml`）：`rune`、`rune-kit`、`qrcodegen`、`k256`、`sha3`、`getrandom`、`hex`、`zeroize`、`serde`/`serde_json`、`ureq`、`directories`、`keyring-core` 与平台 store；构建期 `serde_json` 编译九语言 catalog。

**目录结构：当前实际**（纯视图 + 状态机 + 两个接缝）：

```
src/lib.rs         模块、AppSpec/start、窗口、SCENES、poll、Runtime 测试
src/main.rs        桌面入口，调用库的 start()（Android 由 JNI 调用同一个入口）
src/android_jni.rs Android JNI_OnLoad：把 JavaVM + Application 交给 ndk-context
src/view.rs        Rune 根视图 + toast / 移除 sheet 层
src/app.rs         单一 State 状态机：Screen / Menu / 向导 / SendStage / tick(clock, tx)
src/model.rs       纯 UI 类型与格式化：Network / Asset / Wallet / 金额 / 地址 / 签名阶段
src/keystore.rs    唯一的钥匙存储：Vault trait + 平台后端，只存不透明加密记录；无文件回退
src/keys.rs        应用级主密钥/钱包记录：创建、打开、修改密码
src/seal.rs        应用密码封装：Argon2id + XChaCha20-Poly1305
src/evm.rs         secp256k1 地址派生、Keccak、RLP、EIP-1559 交易与 ERC-20 calldata
src/chain.rs       Polygon JSON-RPC：余额 / nonce / 费用 / gas 估算 / 活动 / 广播 / 回执
src/store.rs       公开钱包记录的本地持久化（不含私钥）
src/theme.rs       AppTheme（深/浅色）、Kit、metrics、渐变
src/i18n.rs        t! / tn! / tf 与九语言 catalog；locale 检测
src/ui/mod.rs      共享 chrome：screen / header / titlebar / 底部菜单 / card / input / notice / sheet / toast / QR
src/ui/list.rs     钱包列表
src/ui/create.rs   创建向导（名称 → 应用密码 → 钥匙串 → 进度 → 完成）
src/ui/home.rs     钱包详情 + 收款 + 转账
src/ui/settings.rs 应用设置
src/ui/icons.rs    矢量图标（20×20，a11y 隐藏）
build.rs           locales/app/*.json → OUT_DIR/locales.rs（校验 key / 占位符 / 九语言完整）
locales/app/       en（源 + 兜底）+ zh-CN zh-TW ko ja ru es pt hi
scripts/check-keys.py 代码 ↔ catalog 校验（`./dev.sh --check`）
```

**平台打包**（纯增量）：

```
android/AndroidManifest.xml  Android 入口（package dev.polygon.wallet）
android/res/                 启动图标
android.sh                   无 Gradle 的 APK 构建 / 安装 / 启动脚本
```

可选后续：`src/chain/` 索引器扩展（当前集中在 `src/chain.rs`）、`src/tasks.rs`（把 std 线程换成 Rune 的任务原语）。

## 3. 账户与链

- 钱包地址是 secp256k1 公钥的 keccak256 后 20 字节，`0x` + 40 hex；`model::is_address` 是唯一格式判断。
- 不存在合约部署：EOA 无需 Safe、无需 factory、无需 owner 集合、无需 `execTransaction`。
- 收款、余额、交易记录、EIP-1559 签名和 `eth_getTransactionByHash` 都是普通 EOA 行为；不依赖 Safe Transaction Service。
- 只读 Polygon 主网徽章（`badge/network`）；`Network::chain_id()` 固定 137。

## 4. 密钥与应用密码

### 4.1 生命周期

1. **创建**：创建向导先让用户设置一个应用密码（至少 8 字符，输入两次）。worker 用 Argon2id（19 MiB、2 轮、1 lane）从密码派生主密钥，以 XChaCha20-Poly1305 封装随机主密钥并存入系统钥匙串；再生成 secp256k1 私钥，用主密钥加密（地址作为关联数据）后存入同一钥匙串。应用密码是应用级的：所有钱包共用。
2. **签名**：转账 review 输入应用密码后启动 worker；worker 打开主密钥记录、取出该地址的加密私钥、在 zeroize 缓冲区内完成签名并返回 65 字节 `r || s || v`，随后立即清零。密码错误不会签名或广播。
3. **删除**：用户在详情页的 danger zone 确认；应用删除该地址的加密记录，再移除公开记录。删除不可逆，但用户此前主动创建的备份不会被应用删除。
4. **备份**：先读完风险提示，选择二维码或文件，两条路径都要求输入应用密码。二维码是解密后的明文私钥；文件是同一密码加密的标准 Ethereum keystore JSON。

### 4.2 平台映射

| 目标 | 后端 | 认证 |
|---|---|---|
| Linux | Secret Service（desktop keyring） | 钥匙串解锁 / polkit |
| macOS | Keychain | 登录钥匙串 / Touch ID |
| Windows | Credential Manager / DPAPI 保护存储 | Windows Hello / 登录凭据 |
| iOS | Keychain | 设备密码 / Face ID / Touch ID |
| Android | Android Keystore 保管 AES 密钥，应用沙箱只存密文记录 | 设备解锁 / Keystore 保护 |

- 没有文件回退。后端不可用时返回 `VaultError::Unavailable`，界面如实说明，不把私钥记录写到更弱的位置。
- 一个应用密码保护所有钱包；启动应用、查看地址和余额不需要密码，创建、转账、显示私钥二维码和生成备份都需要。
- 密码派生：主密钥记录用 Argon2id + XChaCha20-Poly1305；钱包记录用主密钥 + XChaCha20-Poly1305，地址作为关联数据，记录之间不能互换。每次敏感操作只把密钥读入 zeroize 缓冲区，用完立即清零。
- 忘记应用密码无法恢复。修改密码只重新封装主密钥，已生成的备份文件仍使用旧密码。
- Android Keystore 不支持 secp256k1，所以不宣称"在安全区内完成签名"：Keystore 只保管解封记录用的 AES 密钥，secp256k1 签名与其他平台一样在 zeroize 缓冲区内完成，明文不写入文件。
- 多钱包：一个主密钥记录，每个地址一条加密记录；删除一个不影响其他。

### 4.3 存储键

- 统一服务名 `keystore::SERVICE = "polygon-wallet"`；主密钥记录使用固定账户名 `@app-master`，钱包记录使用 `0x…` 地址。
- 钥匙串只存不透明记录，不解析、不存明文私钥；`src/keys.rs` 负责主密钥与钱包记录的加解密。
- 公开钱包记录（名称、地址、余额缓存）可以写应用配置；**除备份页写出的标准 keystore 文件外，任何情况下不写私钥**。

### 4.4 备份格式

- 文件名 `polygon-wallet-<address>.json`。桌面在写入前打开系统保存对话框，由用户选择目录和文件名（默认打开下载目录，没有下载目录时用主目录）；取消对话框不写文件。Android/iOS 没有可浏览的目录选择器，写入应用数据目录的 `backups/`。成功页显示实际写入的完整路径并可复制。
- 文件是标准 Ethereum keystore v3 JSON（MetaMask / Geth 可直接导入）：`version`、`id`、`address`、`crypto.cipher = "aes-128-ctr"`、`cipherparams.iv`、`ciphertext`、`kdf = "pbkdf2"`、`kdfparams = { c: 262144, dklen: 32, prf: "hmac-sha256", salt }`、`mac`。
- 文件密钥：PBKDF2-HMAC-SHA256（262144 轮）派生 32 字节，低 16 字节作 AES-128-CTR 密钥，高 16 字节参与 Keccak-256 MAC；读取时也接受 scrypt 文件。
- 写入前用 `address_from_key` 校验私钥确实属于该地址；写临时文件后 rename，Unix 上权限 `0600`。
- 应用密码至少 8 个字符；二维码只编码 `0x` + 64 位十六进制私钥，由另一台设备直接导入，因此二维码本身不是加密的。应用内恢复页尚未实现。

## 5. 交易

### 5.1 构造

- EIP-1559：`chainId = 137`、`nonce`、`maxPriorityFeePerGas`、`maxFeePerGas`、`gasLimit`、`to`、`value`、`data`。
- POL 转账：`value` 为金额，`data` 为空。
- ERC-20 转账：`to` 为代币合约，`data = transfer(recipient, amount)`，`value = 0`。
- 签名前用 `eth_estimateGas` 读取本次转账的实际 gas，并加 10% 余量；节点拒绝估算时回退到固定的 21_000 / 65_000。
- 费用预览读取 RPC 的 gas price / base fee；刷新失败时沿用上次费用，不凭猜测生成价格。

### 5.2 签名与广播

- 先输入应用密码并打开主密钥，再读取 fresh nonce 和费用，本地构造并计算 signing hash，然后解密该地址的私钥并签名；私钥和签名结果使用后立即清除。
- 广播 `eth_sendRawTransaction`；广播失败时明确"没有广播"，不伪造成功。
- 广播成功即进入 `SendStage::Sent` 并显示交易哈希；后台继续轮询回执，显示等待确认 / 已确认 / 已回滚。
- 后台轮询约一分钟仍无回执时，已发送页提供「检查状态」再次只读查询同一哈希；不重新签名、不重新广播。

### 5.3 校验

- 收款地址必须是 20 字节 hex；不能是当前钱包自己的地址。
- 金额必须在余额内；非 POL 资产发送时 POL 余额必须覆盖手续费。
- 金额全程 `u128` 最小单位，`model::parse_amount` 按当前语言的十进制/分组解析。

### 5.4 交易历史

- 详情页显示最近 5 条转入/转出；**查看全部**打开分页历史页，按时间倒序显示本地已加载的全部记录。
- 第一页由详情页刷新读取，历史页从这份缓存和它的游标继续；**加载更多**每次读取更旧的一页，不重取已显示的页。
- Blockscout v2 用响应里的 `next_page_params` 作为下一页游标；原生交易与代币转账各自分页，游标同时保存两者。两个端点都不再返回游标时显示“已到交易记录末尾”。
- 分页失败保留原游标，**重试**请求同一页，不跳过数据；没有可用的浏览器 API 时，RPC 日志回退只有最近约 4000 个区块，且只能看到 ERC-20 转账，本应用广播的原生转账另行本地记录。
- 失败/回滚的交易不是转账：浏览器接口返回的非 `ok` 原生交易被过滤；广播时写入的本地记录在回执为回滚后删除，交易费仍由链扣除。
- 历史页的列表是虚拟列表，加载更多页不会让所有行同时参与布局；关闭历史页后只保留详情页的第一页缓存。

## 6. 移除与恢复

- **移除**：详情页 danger zone → 确认 sheet → 删除钥匙串里的加密记录 → 移除本地公开记录 → 回到列表。文案明确：先转走余额；删除后不可恢复，用户自己保留的备份文件/二维码不受影响。
- **备份**：详情页「备份私钥」→ 风险提示 → 输入应用密码 → 二维码或 keystore 文件。二维码由另一台设备扫描导入；文件可在 MetaMask/Geth 等兼容钱包中用同一密码导入（见 §4.4）。
- **恢复**：应用内恢复页尚未实现。系统钥匙串同步只能同步加密记录，仍需要应用密码才能解开；标准 keystore 文件可由兼容钱包导入。本版本不假装提供应用内导入。
- 大额安全需求不在本应用内解决：用户应自行使用多设备/多签钱包。

## 7. 界面与本地化

- 页面、key、scene、导航与状态机以 `docs/ui.md` 为准；本文只规定产品行为。
- 九个语言 catalog；英文是源与兜底；`build.rs` 校验 key 与占位符，`scripts/check-keys.py` 校验代码与 catalog 一致。
- 金额按语言格式化（ru/es/pt 小数逗号，hi 印度分组）；计数走 `tn!` 复数规则；相对时间走 `model::relative_time`。
- 应用内选择的语言与底部栏高度/位置写入应用数据目录的 `prefs.json`，下次启动恢复；从未选择过语言时跟随系统语言。
- 所有用户可见文案走 `t!` / `tn!` / `i18n::tf`；`ui/`、`view.rs`、`app.rs`、`model.rs` 不留字面英文。
- 未接线能力如实标注：无钥匙串后端时创建步骤说明并禁用创建；密码错误/未设置密码/广播/签名失败分别显示对应文案；刷新失败继续显示已保存数据。

## 8. 里程碑

| # | 内容 | 完成标志 |
|---|---|---|
| 1 | 产品/界面改为单签 | 2-of-2、中继、R2 移除；应用密码 + 二维码/标准 keystore 备份；九语言与 scene 同步 |
| 2 | 钥匙串后端 | Linux/macOS/Windows/iOS/Android 都已走平台钥匙存储；Android 为 Keystore 加密的沙箱密文 |
| 3 | 地址与签名 | secp256k1 + keccak 派生地址；签名 `r\|\|s\|\|y`；单元测试与已知地址向量 |
| 4 | 链读取 | POL/代币余额、nonce、gas price / base fee；活动通过 explorer 或最近 ERC-20 日志 |
| 5 | 广播 | EIP-1559 构造、广播、回执；`SendStage::Sent` 可达 |
| 6 | 平台打包 | 桌面窗口与 Android APK 入口、钥匙串权限、应用签名；iOS 入口待补 |

## 9. 非目标

- 2-of-2 / 任意多签、Safe 合约、owner 集合、threshold、配对码、中继 Worker。
- 应用启动时的全局解锁密码（应用密码只在创建/转账/备份/二维码时输入）、Cloudflare R2、任何云端密钥或签名服务；备份文件由用户自己上传，应用不代传。
- 测试网、网络切换、多链。
- 绕过备份页的私钥导出、明文备份、把私钥写入日志/剪贴板/应用目录。
- 应用内恢复/导入页（本版本只导出；解密格式留给后续流程）。

这些不做，是因为本项目的定位是**日常方便用的单签钱包**；需要更强安全模型时，用户应选择专门的多签/多设备方案，而不是在本应用里叠一层伪多签。