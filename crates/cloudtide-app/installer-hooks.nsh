!include WinVer.nsh

; Declared before the installer's own sections, so it runs first: before the
; WebView2 download and before anything is copied. CloudTide needs Windows 10
; 1809 (build 17763) or later, for WebView2 and the Cloud Files API.
Section -CloudTideNeedsWindows10
  ${IfNot} ${AtLeastBuild} 17763
    ${If} $LANGUAGE == 1055
      MessageBox MB_OK|MB_ICONSTOP "CloudTide, Windows 10 (sürüm 1809 veya sonrası) ya da Windows 11 gerektirir. Kurulum yapılmadı." /SD IDOK
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "CloudTide needs Windows 10 (version 1809 or later) or Windows 11. Nothing was installed." /SD IDOK
    ${EndIf}
    SetErrorLevel 1
    Quit
  ${EndIf}
SectionEnd

; Uninstall (not an update): ask whether CloudTide's data goes too, unless the
; "Delete the application data" box is already ticked. On yes CloudTide removes
; its settings, sync state, saved sign-ins and cloud folder registrations itself
; (see --purge in src/main.rs). The synced files in the CloudTide folder stay.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} $DeleteAppDataCheckboxState <> 1
      ${If} $LANGUAGE == 1055
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "CloudTide verileri de silinsin mi?$\r$\n$\r$\nAyarlar, OneDrive ve iCloud girişleri ve eşitleme kayıtları silinir; yeniden kurulumda oturum açmanız gerekir. Eşitlenen dosyalarınız silinmez." /SD IDNO IDNO cloudtide_keep
      ${Else}
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Delete CloudTide's data too?$\r$\n$\r$\nSettings, OneDrive and iCloud sign-ins and sync records are removed; you will need to sign in again after reinstalling. Your synced files are not deleted." /SD IDNO IDNO cloudtide_keep
      ${EndIf}
      StrCpy $DeleteAppDataCheckboxState 1
    ${EndIf}
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --purge'
  ${EndIf}
  cloudtide_keep:
!macroend
