Polygon Wallet 开发脚本
=======================

这个文件夹（scripts/）放 Windows 和发布用的辅助脚本，文件名统一用英文：

  run-wallet.cmd / run-wallet.ps1       构建并打开窗口（PowerShell 版 dev.sh）
  build-windows.cmd / build-windows.sh  打包 Windows 测试版 exe 到 dist/
  android-emulator.cmd / .ps1           启动模拟器 + 编译安装 APK
  reset-app-state.sh                    停实例 + 清应用状态目录
  reset-vault.sh / .cmd / .ps1          删除钥匙串里的应用密码和 Cloudflare token
  refactor-parity.ps1                   场景与翻译 key 的对照检查

所有 .cmd 都是双击入口，只负责找到同目录的 .ps1 或 bash 脚本并转发参数。

Windows 启动（run-wallet.cmd）
==============================

作用
  在 Windows 上构建本仓库（D:\web\wallet）的 Polygon Wallet，并打开 390 x 844 的窗口，
  方便手动测试。等价于 ./dev.sh --once；只有 -Watch 才是 dev.sh 的默认监听模式。

用法（在仓库根目录执行，或直接双击）
  scripts\run-wallet.cmd                构建并打开窗口
  scripts\run-wallet.cmd -Scene send    直接停在 send 场景
  scripts\run-wallet.cmd -Watch         保存即重建重开（需要 cargo-watch）
  scripts\run-wallet.cmd -Check         门禁：cargo check --all-targets + test（含翻译 key）+ clippy
  scripts\run-wallet.cmd -List          列出所有场景
  scripts\run-wallet.cmd -Release       优化构建（release）
  scripts\run-wallet.cmd -NoBuild       不编译，直接重开已有 exe
  scripts\run-wallet.cmd --scene home --snap C:\tmp\home.png --settle --scale 2   无窗口截图

  不认识的参数原样交给程序，所以 --snap / --tree / --settle / --scale / --theme / --at
  这些 Rune 工具参数和 dev.sh 一样能用。

实现
  run-wallet.ps1 是实际逻辑（PowerShell 版 dev.sh），.cmd 只负责找到它并转发参数。
  重新构建前会先关掉正在运行的窗口：Windows 锁定 exe，不关掉 cargo 无法覆盖链接。

自检
  set POLYGON_WALLET_DRY_RUN=1
  scripts\run-wallet.cmd -List
  只打印参数解析结果（mode / watch / binArgs），不构建、不开窗。

编译 Windows 测试版
====================

作用
  release 编译成单个 exe，放到仓库的 dist/ 下，方便拷走或发给别人测试。
  不依赖 python3、cargo-watch 或 PowerShell，只要求 Git Bash + Rust (MSVC)。
  locales、图标和界面都编进 exe，没有额外的运行文件。

用法（在 Git Bash 里）
  bash scripts/build-windows.sh               release 构建
  bash scripts/build-windows.sh --debug       更快，exe 更大
  bash scripts/build-windows.sh --check       先跑 check + test
  bash scripts/build-windows.sh --run         构建完直接启动
  bash scripts/build-windows.sh --open        打开 dist/ 文件夹
  bash scripts/build-windows.sh --out DIR     输出到别的目录

  也可以双击 scripts\build-windows.cmd（它会找到 Git Bash 并转发参数）。

注意
  exe 未签名，SmartScreen 可能提示一次。
  运行中的窗口会锁住 exe；重新编译前先关掉它。
  release 首次编译可能要 10–20 分钟。

安卓模拟器（android-emulator.cmd）
==================================

作用
  启动（或复用）Android 模拟器，把本项目的 APK 编译、安装进去并打开应用：一条命令走完
  启动模拟器 -> 编译 APK -> 安装 -> 启动 dev.polygon.wallet。

用法
  双击 scripts\android-emulator.cmd          debug 构建，默认 AVD wallet-avd
  scripts\android-emulator.cmd -Release      release 构建
  scripts\android-emulator.cmd -Avd pixel-avd      换一个 AVD（不存在时按已装的系统镜像创建）
  scripts\android-emulator.cmd -Serial emulator-5554   装到已经连着的设备
  scripts\android-emulator.cmd -NoStart      不启动模拟器，要求 adb 里已有设备
  scripts\android-emulator.cmd -NoBuild      不重新编译，直接安装已有 APK 再打开
  scripts\android-emulator.cmd -ProvisionOnly      只准备 JDK/Kotlin/Python 工具链
  scripts\android-emulator.cmd -NoProvision        不下载工具，用 PATH 上已有的
  scripts\android-emulator.cmd -Pin 1234     启动后把模拟器锁屏 PIN 设为 1234
  scripts\android-emulator.cmd --build-only  只编译 APK，不启动模拟器也不安装
  scripts\android-emulator.cmd --abi arm64-v8a     真机 arm64；不会启动模拟器

  不认识的参数原样交给仓库根目录的 android.sh。

首次运行
  Windows 上 Android 构建需要 JDK 21、Kotlin 编译器和 Python 3。脚本第一次运行会把便携版
  下载到 %LOCALAPPDATA%\polygon-wallet\android-tools（约 300 MB），只在本次进程里把路径
  加进 PATH / JAVA_HOME / KOTLINC，不改系统环境变量。工具已装好的机器用 -NoProvision
  跳过下载（需要它们在 PATH 上，或用 JAVA_HOME / KOTLINC 指定）。
  AVD 不存在时用 SDK 里最新的 x86_64 系统镜像创建（默认名 wallet-avd）。模拟器用 WHPX
  加速，第一次启动要一两分钟；启动后保持运行，之后的运行直接复用。

实现
  android-emulator.ps1 是实际逻辑：找 SDK / adb / emulator，启动并等待系统启动完成
  （sys.boot_completed=1），再调用 android.sh 完成编译、打包、签名、安装和 am start。
  .cmd 只负责找到 .ps1 并转发参数；.ps1 里是 ASCII 输出，中文说明都在这个文件。

自检
  set POLYGON_WALLET_DRY_RUN=1
  scripts\android-emulator.cmd -Release -Avd foo
  只打印 mode / profile / abi / avd / sdk / binArgs，不下载、不启动、不编译。

注意
  重复运行会覆盖安装（adb install -r）。debug APK 约 240 MB，安装需要一点时间；release
  包小得多。应用的启动锁要求系统的人脸/指纹或锁屏密码：新建的模拟器默认没有锁屏，应用会
  停在 "Turn on system unlock"，所以首次运行建议加 -Pin 1234（等价于
  adb shell locksettings set-pin 1234），然后在解锁提示里输入这个 PIN；也可以自己在
  模拟器设置里配锁屏。模拟器窗口自己关掉后，下次运行会重新启动它。
