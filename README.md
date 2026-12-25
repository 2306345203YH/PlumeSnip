# 帧羽 PlumeSnip

一款用 Rust 编写的 Windows 截图与标注工具。按快捷键框选屏幕，截图自动复制到剪贴板。支持多显示器、延迟截图、手写标注、裁剪和托盘常驻。

**PlumeSnip 1.2.0** · Windows x64 · 中文界面

功能以 Windows 10 经典截图工具和“截图和草图”为参照。未包含 Windows 11 新版的录屏和 OCR。

## 开始使用

解压 `PlumeSnip-1.2.0-win64.zip`，运行 `PlumeSnip.exe`。使用源码时请先按下方步骤构建。

从拾图 SnipDesk 升级时，先保存要保留的截图，再从托盘退出旧版。帧羽会沿用原来的快捷键、后台运行和画笔设置。

1. 打开首页左下角 **Win+Shift+S 截图** 开关即可使用系统组合键。开关关闭时使用原来的快捷键，初始为 **Ctrl+Alt+X**。也可选择模式和延迟，再单击“新建”。
2. 取景时按 **1 / 2 / 3 / 4** 依次切换矩形、任意形状、窗口和全屏。拖动鼠标框选或圈选，窗口模式单击目标即可。全屏模式立即截取所有显示器。
3. 截图默认复制到剪贴板。完成标注后按 **Ctrl+C** 复制编辑结果，用 **Ctrl+S** 另存为文件。

延迟可选 1、2、3、4、5、10 秒。例如先选 3 秒，单击“新建”后展开需要截取的菜单。取景工具栏挡住内容时按 Tab 将它移到屏幕另一侧。方向键微调光标，按住 Ctrl 加速，Shift 加方向键开始扩选，Enter 或空格确认。

## 多屏取景与取消

- 取景时画面会暂时定格。可在副屏上直接拖选，也可以从一块屏幕拖到另一块。松开鼠标完成截图。
- 按 **Esc** 或单击右键取消。主窗口取景或倒计时期间，再按一次全局截图快捷键也能取消。切换到其他窗口或更改显示器布局时，取景层自动退出。
- 连续截图时，如果上一张尚未保存，编辑器会显示保存询问。选择“保存”或“不保存”继续，按 **Esc** 取消替换并保留上一张。

## 常用操作

| 操作 | 按键或入口 |
| --- | --- |
| 新建截图、选择模式、设置延时 | Ctrl+N、Alt+M、Alt+D |
| 打开或粘贴图片 | Ctrl+O、Ctrl+V，也可拖入 PNG、JPEG、GIF、BMP |
| 圆珠笔、铅笔、荧光笔、橡皮擦 | Alt+B、Alt+I、Alt+H、Alt+E |
| 笔墨调整 | 单击颜色块、拖动粗细滑块，最右侧圆圈或方框切换笔尖 |
| 擦除整笔或全部标注 | 选中橡皮擦后划过笔画，或点“擦除全部” |
| 直尺、量角器 | Alt+L 开关直尺，尺规菜单切换。按住内部拖动，滚轮旋转，靠近边缘落笔可吸附。Shift 加滚轮调整量角器半径 |
| 触摸书写 | Alt+T 切换。关闭时单指平移，双指可缩放或操作尺规 |
| 裁剪 | Alt+R，拖出选框，移动选区或拖动四角，Enter 确认，Esc 取消 |
| 缩放和平移 | 滚轮缩放，空格拖动或中键平移，Ctrl+0 适应窗口，Ctrl+1 原尺寸 |
| 撤销与重做 | Ctrl+Z、Ctrl+Y 或 Ctrl+Shift+Z |
| 打印与系统共享 | Ctrl+P、Ctrl+U |
| 画图、打开方式、邮件正文或附件 | 右上角的更多菜单 |
| 选项与快捷键帮助 | Alt+O、F1 |

## 使用习惯与数据

- 首页的快捷键开关立即生效，重启后保留。编辑图片时按 **Alt+O**，可在设置中切换 **使用 Win+Shift+S 截图**，点“确定”应用。关闭开关后可以选 PrtSc 或输入其他组合键。注册新按键失败时，旧快捷键仍有效。
- Windows 占用了 Win+Shift+S。仅在选择它时，程序通过进程内的 Windows 键盘钩子处理这个组合键，不保存按键内容。退出帧羽会释放快捷键。程序不卸载系统截图工具，不改注册表、开机启动或系统文件关联。
- 默认关闭主窗口后在后台运行。单击托盘图标或再次运行程序可唤回原窗口。保持自动复制开启并关闭多窗口时，托盘状态下的快捷截图成功后可从系统通知或托盘图标打开编辑器。要完全退出，请右键单击托盘图标并选择“退出程序”。在设置中关闭 **关闭主窗口后在后台运行** 可改为关窗退出。升级时沿用旧配置中的托盘偏好。
- 默认替换或关闭未保存图片前会询问。可启用“保留当前图片，在新窗口中截图”。新窗口独立编辑，主窗口负责保存偏好和监听全局键。另可选择每次标注后更新剪贴板。
- 默认不保存截图历史，不上传截图。偏好文件位置为 `%LOCALAPPDATA%\PlumeSnip\settings.json`。图片只在手动保存、复制或交给所选系统应用时输出。外部编辑、系统共享、邮件使用临时 PNG。请在外部编辑器中另存需要保留的文件。
- 保存支持 PNG、JPEG、GIF、BMP、MHT。任意形状的选区外像素清零，JPEG 和打印用白底。GIF 为单帧。MHT 是嵌入 PNG 的单文件网页。在设置中明确开启附带网址后，才会尝试从截图所在浏览器窗口的工具栏读取带有 http 或 https 协议的地址，只有 MHT 会附上网址。无法识别时省略。
- 窗口截图保存屏幕上的可见画面，遮挡内容也会出现在截图里。受保护内容、UAC 安全桌面和部分硬件叠加层可能无法捕获。邮件需要本机 MAPI 客户端，正文内嵌的显示方式由邮件客户端决定。

## 构建和验证

安装 Rust MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。保留源码中的 `vendor/eframe`，在项目根目录运行以下命令。

```powershell
cargo build --release --locked
.\target\release\plumesnip.exe
```

关闭程序后可运行以下检查。

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
```

以下命令额外运行真实桌面测试，需要解锁的 Windows 桌面。测试会短暂显示色块、取景覆盖层和编辑器，使用独立窗口站验证剪贴板。请等待测试完成再操作鼠标。

```powershell
cargo test --release --locked -- --include-ignored --test-threads=1
```

程序可使用 `PlumeSnip.exe --snip` 直接取景，或以本地图片路径为参数打开编辑器。

## 已验证的范围

在 Windows 10 专业版 19045 上验证了四种取景模式、透明选区、边线、剪贴板、画笔、尺规、裁剪、缩放、导出、延迟、托盘、快捷键冲突和配置迁移。

多屏测试使用 1920 × 1080 横屏和 1152 × 2048 竖屏。在副屏下半部反向拖选测试色块，核对像素，检查 Esc 和拖动中断能否移除取景窗口，再改变色块并核对桌面刷新。连续截图测试覆盖保存询问、取消替换、托盘唤回和空闲 CPU 占用。

没有向外发送邮件、共享图片或实际打印。系统共享验证到本地数据包。未验证实体触控笔、混合 DPI 的全部组合、实际浏览器网址读取、系统通知送达及 Win+Shift+S 的物理按键接管。Windows 10 两款原软件的所有系统级行为尚未逐项比对。

## 开源来源

- 全局快捷键、托盘、部分 Win32 辅助函数与剪贴板代码改编自 [Rust Screen](https://github.com/showdong7/rust-screen/tree/6683cf698872109ffc216afafa5342acf66eca73)，保留其 [MIT 许可](licenses/rust-screen.txt)。
- 源码随附 [eframe 0.29.1](https://github.com/emilk/egui/tree/fe368bacc4a15697e347607e73a56c0299b3d42d/crates/eframe)。为解决 [Windows 隐藏窗口时 CPU 占用过高](https://github.com/emilk/egui/issues/7776)，调整了 `src/native/run.rs` 中等待重绘的逻辑。许可见依赖声明。
- 工具图标及程序图标使用 [Lucide 0.468.0](https://github.com/lucide-icons/lucide/tree/0.468.0) 的字形和剪刀图标，见 [Lucide 许可](licenses/lucide.txt)。
- 桌面界面使用 [egui 与 eframe](https://github.com/emilk/egui)，画布使用 [tiny-skia](https://github.com/linebender/tiny-skia)，系统接口使用 [windows-rs](https://github.com/microsoft/windows-rs)。详见 [依赖声明](licenses/dependencies.txt)。
