<p align="center">
  <img src="assets/edgeshelf.png" width="112" alt="EdgeShelf Icon" />
</p>

<h1 align="center">EdgeShelf</h1>

<p align="center">
  原生 Rust + DirectComposition 打造的 Windows 11 轻量边缘应用分类栏<br/>
  Ultra-lightweight native Rust edge app shelf for Windows 11 with 120Hz+ iOS spring animations.
</p>

---

## 核心特性 / Features

* **保留原生任务栏习惯**：停靠在屏幕 **左侧 / 右侧 / 顶部**，收起时仅留一条极窄触发细条（`SetWindowRgn` 精确裁剪，不遮挡桌面图标点击与拖动）。
* **120Hz+ iOS 弹簧阻尼动画**：基于 `D3D11 + DXGI + DirectComposition + Direct2D` 硬件合成，配合 `DwmFlush()` 严格同步显示器刷新率（120Hz / 144Hz / 165Hz+）；动画收敛后阻塞于 `GetMessageW`，**空闲 0% CPU**。
* **丝滑分类切换与拖拽整理**：
  * 顶部选中标签滑动高亮胶囊 + 内容页轻滑淡入过渡 + 滚轮阻尼滚动。
  * 面板内按住图标可直接**拖动排序**或**拖到分类标签上跨分类移动**。
  * 支持从桌面或资源管理器直接拖入 `.lnk` / `.exe` / `.url` / 文件夹。
* **异步图标解码与多级回退**：独立后台线程提取 `48×48` 图标（不阻塞 120Hz 主线程）；支持 `IShellItemImageFactory` → `.url` `IconFile` → `.lnk` `IShellLinkW` → `ExtractIconExW` 直提 PE 资源回退，并支持右键手动更换图标。
* **自定义背景与原生设置窗口**：
  * 支持 5 套预设配色、任意 `#RRGGBB` 自定义背景色、不透明度滑块（`15% ~ 100%`），以及 **预缩放 + 预烘焙圆角的自定义背景图**（`.png / .jpg / .bmp`）。
  * 按需创建、关闭即销毁的纯 Win32 设置窗口（平时 **0 MB** 后台占用）：分类增删改名、增量扫描桌面、清理失效图标、左右顶停靠切换、开机自动启动。
  * 删除分类时二次确认，非桌面来源的快捷方式自动复制回桌面。
* **外接屏自动置顶与容错**：检测到外接显示器时优先定位并重申 `HWND_TOPMOST`；遇到 `DXGI_ERROR_DEVICE_REMOVED` / 驱动重置自动重建渲染器。
* **极小单文件**：Release 可执行文件仅 **~530 KB**，零 Electron / WebView2 / 运行时依赖。

---

## 快速使用 / Quick Start

1. 从 [Releases](https://github.com/xiangzhijun792-lgtm/EdgeShelf/releases) 下载 `EdgeShelf.exe`（便携版）。
2. 双击运行，程序会自动生成便携配置 `config.json`（也可复制 [`config.example.json`](config.example.json) 修改为 `config.json`）。
3. 鼠标移至屏幕左侧细条（或点击右下角托盘图标）展开面板。
4. 右键托盘图标 → **设置...** 可调节不透明度、背景配色/背景图、面板宽度、分类管理与开机自启。

> 个人 `config.json` 已加入 `.gitignore`，不会包含在仓库中。

---

## 从源码构建 / Build from Source

环境要求：Rust (`stable-x86_64-pc-windows-gnu` 或 `msvc`)、Windows 10/11；可选 Python + Pillow 用于生成与嵌入多尺寸图标。

```powershell
# 编译 Release 版本
cargo build --release

# 复制可执行文件并嵌入 7 档尺寸图标（16~256px）
Copy-Item .\target\release\edge_shelf.exe .\EdgeShelf.exe -Force
python .\tools\embed_icon.py .\EdgeShelf.exe .\assets\edgeshelf.ico
```

---

## License

[MIT](LICENSE)
