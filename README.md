# GlassDock

<p>
  <strong>超轻量 Windows 右侧滑出式液态玻璃文件盒</strong> · 常驻后台低内存 · 双击 Ctrl 秒速唤出 · 支持截图粘贴与文件拖放
</p>

## 特性 Highlights

- **开箱即空白收纳盒**：不主动绑定本地目录，启动就是一个干净空白的文件盒，支持直接拖入任意文件、文件夹或新建多个分组标签。
- **`Ctrl + V` 一键粘贴截图与文件**：在微信、QQ、系统截图工具（`Win + Shift + S`）或浏览器复制图片后，唤出盒子按 `Ctrl + V` 即可自动保存为 PNG 并放进盒子里；也支持直接粘贴剪贴板里的文件。
- **极致轻量常驻**：纯原生 Rust + Win32 + Direct3D 11 / DirectComposition / Direct2D 构建，无 WebView / Electron 开销。抽屉收起时主动释放 GPU 纹理、交换链与图标缓存，后台常驻内存极低、GPU 占用为 0%。
- **1:1 液态玻璃（Liquid Glass）Shader**：
  - 真实捕获面板后方的桌面与窗口画面，在滑动动画期间保持世界坐标锁定折射。
  - 圆角 SDF 边缘斜面弯曲折射 + RGB 光谱色散（Chromatic Aberration）+ 方向性菲涅尔边缘高光 + 鼠标跟随光泽。
  - 支持在面板内直接拖动滑块**实时调节**模糊强度、折射强度、RGB 色散与卡片圆角，支持跟随系统 / 清透冰晶 / 深邃暗玻璃三种主题。
- **自由拖拽调宽 & 右侧悬浮抽屉**：固定在当前显示器工作区最右侧，按下热键从右侧丝滑滑出；鼠标移到面板左边缘即可像普通窗口一样左右拖拽调整宽度；点击外部或按 `Esc` 自动滑回隐藏，右上角支持「钉住」防止自动收起。
- **全局热键与失效自愈**：默认**双击 `Ctrl`**，可在设置页录制任意自定义组合键，内置热键健康检测与自愈机制。
- **绿色单文件便携**：单个 `GlassDock.exe` 即可运行，托盘常驻，支持一键开关开机自启动，配置保存于本地 `glassdock.json`。

## 快捷键说明 Shortcuts

| 快捷键 | 功能 |
| :--- | :--- |
| `双击 Ctrl` | 全局唤出 / 收起 GlassDock（可在设置中录制自定义快捷键） |
| `Ctrl + V` | 将剪贴板截图保存为 PNG 放入盒子，或直接粘贴剪贴板文件 |
| `Ctrl + F` / 直接输入 | 实时搜索当前分组下的文件 |
| `Ctrl + 鼠标滚轮` | 缩放图标大小（网格视图）或调整行高（列表视图） |
| `Enter` | 打开选中文件 / 文件夹 |
| `Delete` | 从盒子里移除选中项 |
| `Esc` | 依次清空搜索 → 关闭设置 → 收起面板 |

## 下载与构建 Download & Build

- **直接下载**：前往本仓库的 **Actions** 构建产物或 **Releases** 页面下载便携版 `GlassDock.exe`。
- **本地源码构建**（Windows MSVC）：
  ```powershell
  cargo build --release
  ```
  编译产物位于 `target/release/GlassDock.exe`。

## 致谢 Credits

- 交互与热键自愈思路参考了开源项目 [Tianyu199509/DeskBox](https://github.com/Tianyu199509/DeskBox)。
- 液态玻璃折射、色散与边缘高光视觉语言参考了 [Liquid Glass UI](https://liquidglass.onemorethink.dev/docs/ai)。

## License

MIT License
