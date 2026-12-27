; GNU 版本动态加载 WebView2。只打包本次构建目录里的加载器，MSVC 可使用静态链接。
!macro NSIS_HOOK_POSTINSTALL
  !searchreplace TIDE_LOADER "${MAINBINARYSRCPATH}" "\${MAINBINARYNAME}.exe" "\WebView2Loader.dll"
  !if /FileExists "${TIDE_LOADER}"
    SetOutPath "$INSTDIR"
    File "${TIDE_LOADER}"
  !endif
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !if /FileExists "${TIDE_LOADER}"
    Delete "$INSTDIR\WebView2Loader.dll"
    RMDir "$INSTDIR"
  !endif
!macroend
