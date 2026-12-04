# zui_translator —— 翻译核心的云编译仓库

只包含"翻译 + 语言检测 + HTML 翻译 + 语言包安装/删除"这一块，另有两个可选功能（运行 build-native 时勾选）：词典查询、文字识别（OCR）。不含朗读、PDF。
编出两个文件给你的软件用：

| 平台 | 产物 | 放哪里 |
|---|---|---|
| 安卓 arm64 | `libzui_translator.so` + `libc++_shared.so` | `ZUI.Android` 的 arm64-v8a 原生库（两个都要） |
| Windows x64 | `zui_translator.dll` | `ZUI.Desktop` 输出目录 |

## 使用步骤
1. 新建一个 GitHub 仓库（只放这个文件夹的内容，你的软件代码不用上传）。
2. 推送后到 Actions 页面运行 `build-native`（也可以手动点 Run workflow）。
3. 任务各自独立：`android-arm64` 和 `windows-xwin`（static / dynamic 两个版本）。
   优先用 **static**（不需要用户装 VC++ 运行库）；static 编不过时先用 dynamic 的 dll 测功能。
   日志里有 "dll 依赖" 一项，列出 dll 依赖了哪些系统库。
   （曾经有第二种 Windows 编译方式 windows-native，因为 GitHub 的 Windows 机器上 Visual Studio
   要求 clang 22 以上而放弃，现已移除。）
4. 全部跑完后（不管成功失败），到本次运行页面最下方的 Artifacts 里下载 **final-log**，
   里面的 `final-log.txt` 汇总了每个任务的状态、工具版本、dll 依赖、报错行和日志结尾，直接发给我即可。
5. **可选功能**（手动运行 `build-native` 时在弹出的选项里勾选，都不勾就是最基础的翻译核心）：
   - `dictionary`：词典查询，导出 `zt_lookup`。
   - `ocr`：文字识别，导出 `zt_ocr_recognize`（传入 RGBA 像素，返回识别出的文字和每块文字的位置）。
     另有"在图片上翻译"：`zt_ocr_overlay_create`（识别 + 翻译 + 擦掉原文）、`zt_ocr_overlay_render`（把译文画回图上）、
     `zt_ocr_overlay_retranslate`（换目标语言只重新翻译）、`zt_ocr_overlay_free`、`zt_free_buffer`。
     画字用调用方告诉它的系统字体（不带字体文件），排版渲染是纯 Rust，不增加 C++ 依赖。
     会多编一个 C++ 推理库（MNN），编译更久。识别用的模型（PP-OCR 检测 + 按文字体系分的识别模型）
     不在 dll 里，和翻译包一样由语言包安装流程下载，已经在语言目录 `index_v7.json` 里。
6. `csharp/翻译原生.cs` 放进你的项目；语言目录文件 `index_v7.json` 从安卓翻译应用的
   `app/src/main/assets/` 里取，作为你软件的内置资源。

## 安卓项目里加载原生库（示例，csproj 里）
```xml
<ItemGroup>
  <AndroidNativeLibrary Include="native\arm64-v8a\libzui_translator.so" />
  <AndroidNativeLibrary Include="native\arm64-v8a\libc++_shared.so" />
</ItemGroup>
```
