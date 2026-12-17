; Remove only the exact command belonging to this installation.
!macro NSIS_HOOK_PREUNINSTALL
  Push $0
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "com.liliangshan.aiimagebridge"
  ${If} $0 == '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${AndIf} $UpdateMode != 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "com.liliangshan.aiimagebridge"
  ${EndIf}
  Pop $0
!macroend
