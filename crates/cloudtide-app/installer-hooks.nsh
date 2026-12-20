; Uninstall with "Delete the application data" ticked: CloudTide removes its
; settings, sync state, saved sign-ins and cloud folder registrations itself
; (see --purge in src/main.rs). The synced files in the CloudTide folder stay.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --purge'
  ${EndIf}
!macroend
