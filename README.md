<img src="assets/icon.png" width="96" alt="GlassDock Icon">

# GlassDock

<p>
  <strong>超轻量 Windows 右侧滑出式液态玻璃文件盒</strong> · 后台常驻约 4–10 MB · 双击 Ctrl 秒速唤出 · 支持截图粘贴与文件拖放
</p>

## 特性 Highlights

- **极低常驻内存（~4–10 MB）**：纯原生 Rust + Win32 + Direct3D 11 / DirectComposition / Direct2D 构建。启动常驻托盘时**延迟加载 GPU**；抽屉收起后主动释放交换链、半分辨率模糊纹理与图标缓存，并回收工作集内存页，后台 GPU 占用 0%。
- **直接关联本地文件夹（拖入即移动）**：抽屉直接链接到用户指定的真实文件夹（首次启动默认使用便携目录 `GlassDock_Box`，可在底部「更改目录」、分组右键菜单或设置页随时更换，点击 `+` 可链接多个文件夹分组）。把桌面或资源管理器里的文件/文件夹拖进抽屉后会**直接移动**进关联文件夹，原位置不再显示；拖出抽屉也会实时同步。
- **`Ctrl + V` 一键粘贴截图与文件**：在微信、QQ、系统截图工具（`Win + Shift + S`）或浏览器复制图片后，唤出盒子按 `Ctrl + V` 即可自动保存为 PNG 存入当前关联文件夹；也支持直接粘贴剪贴板里的文件（`Ctrl + X` 剪切粘贴为移动，`Ctrl + C` 复制粘贴为复制）。
- **1:1 液态玻璃（Liquid Glass）Shader**：
  - 真实捕获面板后方的桌面与窗口画面，在滑动动画期间保持世界坐标锁定折射。
  - 圆角 SDF 边缘斜面弯曲折射 + RGB 光谱色散 + 方向性菲涅尔边缘高光 + 顶部柔光渐变 + 亮色壁纸自适应外描边。
  - 支持在面板内直接拖动滑块**实时调节**模糊强度、折射强度、RGB 色散与卡片圆角，支持跟随系统 / 清透冰晶 / 深邃暗玻璃三种主题。
- **自由拖拽调宽高 & 右侧悬浮抽屉**：固定在当前显示器工作区最右侧，按下热键从右侧丝滑滑出；鼠标移到面板**左边缘、上/下边缘或左上/左下角**即可自由拖拽调整宽度与高度并自动保存配置；点击外部或按 `Esc` 自动滑回隐藏，右上角支持「钉住」防止自动收起。
- **全局热键与失效自愈**：默认**双击 `Ctrl`**，可在设置页录制任意自定义组合键，内置热键健康检测与自愈机制。
- **绿色单文件便携**：单个 `GlassDock.exe` 嵌入高清图标与版本信息，托盘常驻，支持一键开关开机自启动，配置保存于本地 `glassdock.json`。

## 快捷键说明 Shortcuts

| 快捷键 | 功能 |
| :--- | :--- |
| `双击 Ctrl` | 全局唤出 / 收起 GlassDock（可在设置中录制自定义快捷键） |
| `Ctrl + V` | 将剪贴板截图保存为 PNG 放入盒子，或直接粘贴剪贴板文件 |
| `Ctrl + F` / 直接输入 | 实时搜索当前分组下的文件 |
| `Ctrl + 鼠标滚轮` | 缩放图标大小（网格视图）或调整行高（列表视图） |
| `Enter` | 打开选中文件 / 确认重命名 |
| `Delete` | 将选中文件移至回收站 |
| `Esc` | 依次清空搜索 → 关闭设置 → 收起面板 |

## 下载与构建 Download & Build

- **直接下载**：前往本仓库的 **Actions** 构建产物或 **Releases** 页面下载便携版 `GlassDock.exe`。
- **本地源码构建**（Windows MSVC）：
  ```powershell
  cargo build --release
  ```
  编译产物位于 `target/release/GlassDock.exe`。

## 致谢 Credits

- 架构与极低内存优化思路参考了同作者开源项目 [FridayX-Studio/glass-todo](https://github.com/FridayX-Studio/glass-todo)。
- 快捷唤出与热键自愈思路参考了开源项目 [Tianyu199509/DeskBox](https://github.com/Tianyu199509/DeskBox)。
- 液态玻璃折射、色散与边缘高光视觉语言参考了 [Liquid Glass UI](https://liquidglass.onemorethink.dev/docs/ai)。

## License

MIT License
