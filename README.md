# GlassDock

<p>
  <strong>超轻量 Windows 右侧滑出式液态玻璃文件盒</strong> · 常驻后台低内存 · 快捷键秒速唤出 · GPU 物理折射与色散渲染
</p>

## 特性 Highlights

- **极致轻量常驻**：纯原生 Rust + Win32 + Direct3D 11 / DirectComposition / Direct2D 构建，无 WebView / Electron 开销。抽屉收起时主动释放 GPU 纹理、交换链与图标缓存，后台常驻内存极低、GPU 占用为 0%。
- **1:1 液态玻璃（Liquid Glass）Shader**：
  - 真实捕获面板后方的桌面与窗口画面，在滑动动画期间保持世界坐标锁定折射。
  - 圆角 SDF 边缘斜面弯曲折射 + RGB 光谱色散（Chromatic Aberration）+ 方向性菲涅尔边缘高光 + 鼠标跟随光泽。
  - 支持在面板内直接拖动滑块**实时调节**模糊强度、折射强度、RGB 色散、卡片圆角与抽屉宽度，支持跟随系统 / 清透冰晶 / 深邃暗玻璃三种主题。
- **右侧滑出悬浮抽屉**：固定在当前显示器工作区最右侧，按下全局热键从右侧丝滑滑出；点击外部或按 `Esc` 自动滑回隐藏，右上角支持「钉住」防止自动收起。
- **多标签文件管理**：
  - 同时支持 **本地文件夹映射**（桌面、下载、任意自选目录，支持双击进入子目录与返回）与 **虚拟收藏标签**（不移动原文件）。
  - **双向原生拖放**：外部文件拖入收藏或复制进文件夹；直接从 GlassDock 拖出文件到微信、浏览器、桌面或任意应用。
  - **高效交互**：顶部实时搜索过滤（`Ctrl+F` 或直接打字）、网格 / 列表视图切换、`Ctrl + 滚轮` 缩放图标、右键菜单（打开 / 在资源管理器中显示 / 复制文件与路径 / `F2` 重命名 / 删除到回收站）。
- **全局热键与失效自愈**：默认 `Alt + Space`，支持一键切换 `F7`、`双击 Ctrl` 或录制任意自定义组合键，内置热键健康检测与自愈机制。
- **绿色单文件便携**：单个 `GlassDock.exe` 即可运行，托盘常驻，支持一键开关开机自启动，配置保存于本地 `glassdock.json`。

## 快捷键说明 Shortcuts

| 快捷键 | 功能 |
| :--- | :--- |
| `Alt + Space` | 全局唤出 / 收起 GlassDock（可在设置中修改为 `F7`、`双击 Ctrl` 或自定义） |
| `Ctrl + F` / 直接输入 | 实时搜索当前标签下的文件 |
| `Ctrl + 鼠标滚轮` | 缩放图标大小（网格视图）或调整行高（列表视图） |
| `Enter` | 打开选中文件 / 进入选中子文件夹 |
| `Backspace` | 返回上一级目录 |
| `F2` | 重命名选中文件（真实文件夹标签内） |
| `Delete` | 删除到回收站（真实文件夹）或从收藏移除（虚拟标签） |
| `Esc` | 依次清空搜索 → 返回上级 → 关闭设置 → 收起面板 |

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
