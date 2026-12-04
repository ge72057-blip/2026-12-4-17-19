# 让所有用 CMake 编译的 C/C++ 库（slimt、ruy、cpuinfo、sentencepiece 等）改用静态运行库（/MT），
# 与 Rust 的 crt-static 和 cld2 保持一致，否则链接时会出现 RuntimeLibrary 不一致的错误
# （MT_StaticRelease 与 MD_DynamicRelease 混在一起）。
#
# slimt-sys 的构建脚本只转发 CMAKE_TOOLCHAIN_FILE 这类变量，所以借这个入口传进来。
# 注意：它会顶替 cargo-xwin 自己生成的工具链文件（里面有 Windows 目标和 clang-cl 的设置），
# 所以必须先把那个文件包含进来，再追加我们的设置。
set(_xwin_toolchain "$ENV{HOME}/.cache/cargo-xwin/cmake/clang-cl/x86_64-pc-windows-msvc-toolchain.cmake")
if(EXISTS "${_xwin_toolchain}")
  include("${_xwin_toolchain}")
else()
  message(FATAL_ERROR "找不到 cargo-xwin 的工具链文件: ${_xwin_toolchain}")
endif()

# 新版 CMake 的“运行库选择”写法（对声明了较新 cmake_minimum_required 的子项目有效）。
set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")

# 上面这两行管不到 bindings/CMakeLists.txt 这一层：它的 cmake_minimum_required(3.5.1) 比本文件
# 先执行，策略 CMP0091 保持“未设置”（旧行为）。旧行为下 CMake 会把 /MD 写进每个构建类型的
# 默认编译参数（CMAKE_<语言>_FLAGS_<类型>），而且这些参数是全局缓存变量，所有子项目都会吃到，
# 并且排在 cmake-rs 传进来的 -MT 之后，后出现的 /MD 生效 —— 结果整个 CMake 编出来的库全是动态运行库。
#
# 所以再借 CMAKE_USER_MAKE_RULES_OVERRIDE 这个钩子：它在 CMake 写好平台默认参数之后、
# 正式使用之前被加载，在那里把 /MD 换成 /MT，其余默认参数原样保留。
# cargo-xwin 自己也占用了这个钩子（用来修 macOS 路径），所以先把它的文件包含进来。
set(ZUI_XWIN_OVERRIDE "${CMAKE_USER_MAKE_RULES_OVERRIDE}")
set(ZUI_STATIC_CRT_OVERRIDE "${CMAKE_CURRENT_LIST_DIR}/static-crt-override.cmake")
set(CMAKE_USER_MAKE_RULES_OVERRIDE "${ZUI_STATIC_CRT_OVERRIDE}")
