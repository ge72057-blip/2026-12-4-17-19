# 由 static-crt.cmake 通过 CMAKE_USER_MAKE_RULES_OVERRIDE 加载，说明见那个文件。

# 先执行 cargo-xwin 原有的覆盖文件（没有它，clang-cl 在某些路径下会把输入文件当成参数）。
if(ZUI_XWIN_OVERRIDE AND EXISTS "${ZUI_XWIN_OVERRIDE}")
  include("${ZUI_XWIN_OVERRIDE}")
endif()

# 把各个构建类型默认参数里的动态运行库（/MD、/MDd）换成静态运行库（/MT、/MTd）。
foreach(_lang C CXX)
  foreach(_cfg "" _DEBUG _RELEASE _RELWITHDEBINFO _MINSIZEREL)
    set(_var "CMAKE_${_lang}_FLAGS${_cfg}_INIT")
    if(DEFINED ${_var})
      string(REGEX REPLACE "(^| )/MD(d?)( |$)" "\\1/MT\\2\\3" ${_var} "${${_var}}")
    endif()
  endforeach()
endforeach()
