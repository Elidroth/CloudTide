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
