; Tauri NSIS hooks. Moves a locked hook helper aside so an upgrade can
; replace it, restores it if a previous attempt was left half-done, and
; deletes the aside copy after a successful install.
; WebView2 is installed by the bundle bootstrapper (webviewInstallMode).

!macro AGENT_HUD_PUT_BACK NAME
  IfFileExists "$INSTDIR\${NAME}" +3 0
  IfFileExists "$INSTDIR\${NAME}.old" 0 +2
    Rename "$INSTDIR\${NAME}.old" "$INSTDIR\${NAME}"
!macroend

!macro AGENT_HUD_MOVE_ASIDE NAME
  ${If} ${FileExists} "$INSTDIR\${NAME}"
    Delete "$INSTDIR\${NAME}.old"
    StrCpy $1 0
    ${Do}
      ClearErrors
      Rename "$INSTDIR\${NAME}" "$INSTDIR\${NAME}.old"
      ${IfNot} ${Errors}
        ${ExitDo}
      ${EndIf}
      Sleep 500
      IntOp $1 $1 + 1
    ${LoopUntil} $1 >= 20
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro AGENT_HUD_PUT_BACK "agent-hud.exe"
  !insertmacro AGENT_HUD_PUT_BACK "agent-hud-hook.exe"
  !insertmacro AGENT_HUD_MOVE_ASIDE "agent-hud-hook.exe"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\agent-hud.exe.old"
  Delete "$INSTDIR\agent-hud-hook.exe.old"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
