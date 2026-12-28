; Prism NSIS installer hooks (included by Tauri's NSIS template).
; Registers the browser native messaging host and the magnet: link handler for the
; current user, and removes them again on uninstall.

; Show the install log on the progress page instead of hiding it behind "Show details".
ShowInstDetails show

; The browser keeps the native messaging host running while the extension is connected, which
; locks prism-native-host.exe. Stop it before files are replaced or removed; the extension
; reconnects on its own afterwards. Copies moved aside by an earlier update (see below) go too.
!macro PRISM_STOP_HOST
  DetailPrint "Stopping the browser helper..."
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /F /IM prism-native-host.exe'
  Sleep 300
  Delete "$INSTDIR\prism-native-host.old*.exe"
!macroend

; The extension starts the host again with its next message, often before the installer gets
; to the file, and writing it then fails ("Error opening file for writing"). Windows lets a
; running program be renamed, so a host that is still there is moved aside and the new one is
; written under its name. The moved copy is deleted by the next update or uninstall.
!macro PRISM_FREE_HOST_FILE
  ClearErrors
  Delete "$INSTDIR\prism-native-host.exe"
  ${If} ${Errors}
    StrCpy $R9 0
    ${Do}
      IntOp $R9 $R9 + 1
    ${LoopWhile} ${FileExists} "$INSTDIR\prism-native-host.old$R9.exe"
    DetailPrint "The browser helper is in use; moving it aside."
    Rename "$INSTDIR\prism-native-host.exe" "$INSTDIR\prism-native-host.old$R9.exe"
  ${EndIf}
!macroend

; Up to 1.3.17 the program was prism.exe and the app ID dev.prism.manager. An update has to take
; along what still points there: shortcuts, the Start menu's app ID (Windows shows no notifications
; for an ID without a shortcut) and taskbar pins.
;
; Before the files are copied: older shortcuts are still called "Prism.lnk"; installer.nsi looks for
; "Prism Relay.lnk". Windows shows a shortcut's name as the app's name on notifications and in Start.
!macro PRISM_RENAME_SHORTCUT DIR
  ${If} ${FileExists} "${DIR}\Prism.lnk"
    !insertmacro IsShortcutTarget "${DIR}\Prism.lnk" "$INSTDIR\prism.exe"
    Pop $0
    ${If} $0 = 1
      Delete "${DIR}\Prism Relay.lnk"
      Rename "${DIR}\Prism.lnk" "${DIR}\Prism Relay.lnk"
    ${EndIf}
  ${EndIf}
!macroend

; After the files are copied: point it at prism-relay.exe and give it the app ID.
!macro PRISM_UPDATE_SHORTCUT LNK
  ${If} ${FileExists} "${LNK}"
    !insertmacro IsShortcutTarget "${LNK}" "$INSTDIR\prism.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro SetShortcutTarget "${LNK}" "$INSTDIR\prism-relay.exe"
    ${EndIf}
    !insertmacro IsShortcutTarget "${LNK}" "$INSTDIR\prism-relay.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro SetLnkAppUserModelId "${LNK}"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PRISM_STOP_HOST
  !insertmacro PRISM_FREE_HOST_FILE
  ; installer.nsi closes a running prism-relay.exe; an older version runs as prism.exe.
  ${If} ${FileExists} "$INSTDIR\prism.exe"
    !insertmacro CheckIfAppIsRunning "$INSTDIR\prism.exe" "Prism Relay"
  ${EndIf}
  !insertmacro PRISM_RENAME_SHORTCUT "$SMPROGRAMS"
  !insertmacro PRISM_RENAME_SHORTCUT "$DESKTOP"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Updating the shortcuts..."
  Delete "$INSTDIR\prism.exe"
  !insertmacro PRISM_UPDATE_SHORTCUT "$SMPROGRAMS\Prism Relay.lnk"
  !insertmacro PRISM_UPDATE_SHORTCUT "$DESKTOP\Prism Relay.lnk"
  !insertmacro PRISM_UPDATE_SHORTCUT "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Prism.lnk"
  !insertmacro PRISM_UPDATE_SHORTCUT "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Prism Relay.lnk"
  DetailPrint "Registering browser integration..."
  nsExec::ExecToLog '"$INSTDIR\prism-native-host.exe" register'
  WriteRegStr HKCU "Software\Classes\magnet" "" "URL:Magnet link"
  WriteRegStr HKCU "Software\Classes\magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\magnet\DefaultIcon" "" "$INSTDIR\prism-relay.exe,0"
  WriteRegStr HKCU "Software\Classes\magnet\shell\open\command" "" '"$INSTDIR\prism-relay.exe" "%1"'
  ; Windows offers only registered applications in "Select an app to open this 'magnet' link"
  ; and in Default apps, once another program has claimed magnet links (#197): Prism's own
  ; ProgID, its capabilities, and its entry in RegisteredApplications.
  WriteRegStr HKCU "Software\Classes\Prism.Magnet" "" "Magnet link"
  WriteRegStr HKCU "Software\Classes\Prism.Magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\Prism.Magnet\DefaultIcon" "" "$INSTDIR\prism-relay.exe,0"
  WriteRegStr HKCU "Software\Classes\Prism.Magnet\shell\open\command" "" '"$INSTDIR\prism-relay.exe" "%1"'
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationName" "Prism Relay"
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationDescription" "Download manager for files, videos and torrents"
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationIcon" "$INSTDIR\prism-relay.exe,0"
  WriteRegStr HKCU "Software\Prism\Capabilities\URLAssociations" "magnet" "Prism.Magnet"
  WriteRegStr HKCU "Software\RegisteredApplications" "Prism" "Software\Prism\Capabilities"
  ; prism-relay://add?url=... links open Add URL with the address filled in.
  WriteRegStr HKCU "Software\Classes\prism-relay" "" "URL:Prism Relay link"
  WriteRegStr HKCU "Software\Classes\prism-relay" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\prism-relay\DefaultIcon" "" "$INSTDIR\prism-relay.exe,0"
  WriteRegStr HKCU "Software\Classes\prism-relay\shell\open\command" "" '"$INSTDIR\prism-relay.exe" "%1"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing browser integration..."
  nsExec::ExecToLog '"$INSTDIR\prism-native-host.exe" unregister'
  !insertmacro PRISM_STOP_HOST
  ; Only remove the magnet handler if it still points at this installation.
  ReadRegStr $0 HKCU "Software\Classes\magnet\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\prism-relay.exe" "%1"' 0 +2
    DeleteRegKey HKCU "Software\Classes\magnet"
  ReadRegStr $0 HKCU "Software\Classes\prism-relay\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\prism-relay.exe" "%1"' 0 +2
    DeleteRegKey HKCU "Software\Classes\prism-relay"
  ; Prism's registration as a magnet handler (#197), when it belongs to this installation.
  ReadRegStr $0 HKCU "Software\Classes\Prism.Magnet\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\prism-relay.exe" "%1"' 0 +4
    DeleteRegKey HKCU "Software\Classes\Prism.Magnet"
    DeleteRegKey HKCU "Software\Prism\Capabilities"
    DeleteRegValue HKCU "Software\RegisteredApplications" "Prism"
!macroend
