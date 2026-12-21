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

; Prism Relay: the shortcuts carry the edition's name. Windows shows a shortcut's name as the
; app's name on notifications, in Start and in search, while productName stays "Prism" so that
; installed copies keep updating in place. Tauri creates "Prism.lnk" (on a fresh install) or
; leaves the existing one (on an update), so this renames it each time, keeping its app ID.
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

!macro PRISM_DELETE_SHORTCUT DIR
  ${If} ${FileExists} "${DIR}\Prism Relay.lnk"
    !insertmacro IsShortcutTarget "${DIR}\Prism Relay.lnk" "$INSTDIR\prism.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "${DIR}\Prism Relay.lnk"
      Delete "${DIR}\Prism Relay.lnk"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PRISM_STOP_HOST
  !insertmacro PRISM_FREE_HOST_FILE
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Naming the shortcuts Prism Relay..."
  !insertmacro PRISM_RENAME_SHORTCUT "$SMPROGRAMS"
  !insertmacro PRISM_RENAME_SHORTCUT "$DESKTOP"
  ; Apps & features lists it as Prism Relay (the key keeps its name, so updates still find it).
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "Prism Relay"
  DetailPrint "Registering browser integration..."
  nsExec::ExecToLog '"$INSTDIR\prism-native-host.exe" register'
  WriteRegStr HKCU "Software\Classes\magnet" "" "URL:Magnet link"
  WriteRegStr HKCU "Software\Classes\magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\magnet\DefaultIcon" "" "$INSTDIR\prism.exe,0"
  WriteRegStr HKCU "Software\Classes\magnet\shell\open\command" "" '"$INSTDIR\prism.exe" "%1"'
  ; Windows offers only registered applications in "Select an app to open this 'magnet' link"
  ; and in Default apps, once another program has claimed magnet links (#197): Prism's own
  ; ProgID, its capabilities, and its entry in RegisteredApplications.
  WriteRegStr HKCU "Software\Classes\Prism.Magnet" "" "Magnet link"
  WriteRegStr HKCU "Software\Classes\Prism.Magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\Prism.Magnet\DefaultIcon" "" "$INSTDIR\prism.exe,0"
  WriteRegStr HKCU "Software\Classes\Prism.Magnet\shell\open\command" "" '"$INSTDIR\prism.exe" "%1"'
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationName" "Prism Relay"
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationDescription" "Download manager for files, videos and torrents"
  WriteRegStr HKCU "Software\Prism\Capabilities" "ApplicationIcon" "$INSTDIR\prism.exe,0"
  WriteRegStr HKCU "Software\Prism\Capabilities\URLAssociations" "magnet" "Prism.Magnet"
  WriteRegStr HKCU "Software\RegisteredApplications" "Prism" "Software\Prism\Capabilities"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PRISM_DELETE_SHORTCUT "$SMPROGRAMS"
  !insertmacro PRISM_DELETE_SHORTCUT "$DESKTOP"
  DetailPrint "Removing browser integration..."
  nsExec::ExecToLog '"$INSTDIR\prism-native-host.exe" unregister'
  !insertmacro PRISM_STOP_HOST
  ; Only remove the magnet handler if it still points at this installation.
  ReadRegStr $0 HKCU "Software\Classes\magnet\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\prism.exe" "%1"' 0 +2
    DeleteRegKey HKCU "Software\Classes\magnet"
  ; Prism's registration as a magnet handler (#197), when it belongs to this installation.
  ReadRegStr $0 HKCU "Software\Classes\Prism.Magnet\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\prism.exe" "%1"' 0 +4
    DeleteRegKey HKCU "Software\Classes\Prism.Magnet"
    DeleteRegKey HKCU "Software\Prism\Capabilities"
    DeleteRegValue HKCU "Software\RegisteredApplications" "Prism"
!macroend
