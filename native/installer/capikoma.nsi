; Capikoma for Windows: a per-user install (no admin) in %LOCALAPPDATA%\Programs\Capikoma, a Start menu entry and an
; uninstaller in Apps. Built on Linux by scripts/native-release.sh:
;   makensis -DVERSION=3.6.0 -DEXE=<capikoma.exe> -DCLI=<capishot-cli.exe> -DRUNTIME=<dir with onnxruntime.dll, DirectML.dll, licenses/>
;            -DICON=<icon.ico> -DOUTFILE=<setup.exe> -DBUNDLE=<id of the CLI + runtime> native/installer/capikoma.nsi
; Beside capikoma.exe: capishot-cli.exe (the GPU worker's Manga LaMa and upscales) and ONNX Runtime with DirectML
; (onnxruntime.dll, DirectML.dll), one set loaded by both the editor's Quitar con IA and capishot-cli.
;
; It is also how the app updates (native/update): the app runs it with /P /UPDATE /R and closes. Capikoma Desktop
; 2.0.x's Tauri updater passes the same flags, so 2.0.x lands here too: the webview install it finds is uninstalled
; (its files, shortcuts and autostart; the person's data stays) before this one goes in.
;   /S silent, /P progress only, /UPDATE an update (no new desktop shortcut), /R start Capikoma at the end.

Unicode true
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define PRODUCT "Capikoma"
!define PUBLISHER "Capichan"
!define HOMEPAGE "https://capichan.com/capikoma"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
; capikoma://invite?token=… opens the app with the link (an invitation taken at once)
!define URLKEY "Software\Classes\capikoma"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
BrandingText "${PRODUCT} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "${PUBLISHER}"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifdef ICON
  !define MUI_ICON "${ICON}"
  !define MUI_UNICON "${ICON}"
!endif

Var Passive
Var Update
Var Restart
Var HadDesktop

!define MUI_FINISHPAGE_RUN "$INSTDIR\capikoma.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir Capikoma"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipWhenPassive
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"

Function .onInit
  SetShellVarContext current
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/P" $R1
  ${IfNot} ${Errors}
    StrCpy $Passive 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/R" $R1
  ${IfNot} ${Errors}
    StrCpy $Restart 1
  ${EndIf}
  ${If} ${Silent}
    StrCpy $Passive 1
  ${EndIf}
FunctionEnd

; Progress only: the finish page (and its "Abrir Capikoma") only when someone runs the installer by hand.
Function SkipWhenPassive
  ${If} $Passive == 1
    Abort
  ${EndIf}
FunctionEnd

; Capikoma Desktop 2.0.x (Tauri, %LOCALAPPDATA%\Capikoma) out first, by its own uninstaller, silently: its shortcuts,
; its autostart and its uninstall entry go; %APPDATA%\com.capichan.capikoma (the person's settings) stays.
; A file of the app replaced: deleted, or moved aside when it is in use (removed at the next install or uninstall).
!macro Replace NAME
  Delete "$INSTDIR\${NAME}.old"
  ${If} ${FileExists} "$INSTDIR\${NAME}"
    ClearErrors
    Delete "$INSTDIR\${NAME}"
    ${If} ${Errors}
      Rename "$INSTDIR\${NAME}" "$INSTDIR\${NAME}.old"
    ${EndIf}
  ${EndIf}
!macroend

Function RemoveWebviewApp
  ReadRegStr $R0 HKCU "${UNINSTKEY}" "InstallLocation"
  ReadRegStr $R1 HKCU "${UNINSTKEY}" "MainBinaryName"
  ${If} $R0 == ""
  ${OrIf} $R1 == ""
    Return ; not Tauri's (ours writes no MainBinaryName)
  ${EndIf}
  StrCpy $R2 $R0 1
  ${If} $R2 == '"'
    StrCpy $R0 $R0 "" 1
    StrCpy $R0 $R0 -1
  ${EndIf}
  ${If} $R0 == $INSTDIR
    Return
  ${EndIf}
  DetailPrint "Quitando Capikoma Desktop (versión con navegador) de $R0"
  ; it closed itself before running this setup; wait a moment in case it is still exiting
  StrCpy $R3 0
  ${While} $R3 < 20
    ClearErrors
    FileOpen $R4 "$R0\$R1" a
    ${IfNot} ${Errors}
      FileClose $R4
      ${Break}
    ${EndIf}
    Sleep 500
    IntOp $R3 $R3 + 1
  ${EndWhile}
  ${If} ${FileExists} "$R0\uninstall.exe"
    ExecWait '"$R0\uninstall.exe" /S _?=$R0'
    Delete "$R0\uninstall.exe"
  ${EndIf}
  RMDir "$R0"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegValue HKCU "${RUNKEY}" "${PRODUCT}"
FunctionEnd

Section "Capikoma" SecMain
  ${If} ${FileExists} "$DESKTOP\${PRODUCT}.lnk"
    StrCpy $HadDesktop 1 ; 2.0.x's uninstaller removes it, put back below
  ${EndIf}
  Call RemoveWebviewApp
  SetOutPath "$INSTDIR"
  ; the running app can't be overwritten but can be moved aside; it removes capikoma.exe.old when it starts again
  ; (the app stops its worker before it runs this setup; Capishot's sessions close with it)
  !insertmacro Replace "capikoma.exe"
  !insertmacro Replace "capishot-cli.exe"
  !insertmacro Replace "onnxruntime.dll"
  !insertmacro Replace "DirectML.dll"
  ClearErrors
  File "/oname=capikoma.exe" "${EXE}"
  File "/oname=capishot-cli.exe" "${CLI}"
  File "${RUNTIME}\onnxruntime.dll"
  File "${RUNTIME}\DirectML.dll"
  ${If} ${Errors}
    Abort "No pude escribir en $INSTDIR"
  ${EndIf}
  ; what sits beside the app (Capishot CLI + ONNX Runtime + DirectML): an update of the app alone for the same files
  ; is taken without this installer (native/update)
  FileOpen $0 "$INSTDIR\bundle.txt" w
  FileWrite $0 "${BUNDLE}"
  FileClose $0
  SetOutPath "$INSTDIR\licenses"
  File "${RUNTIME}\licenses\*.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\capikoma.exe"
  ${If} $Update != 1
  ${OrIf} $HadDesktop == 1
    CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\capikoma.exe"
  ${EndIf}

  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTKEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\capikoma.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" $0
  WriteRegStr HKCU "${URLKEY}" "" "URL:Capikoma"
  WriteRegStr HKCU "${URLKEY}" "URL Protocol" ""
  WriteRegStr HKCU "${URLKEY}\DefaultIcon" "" '"$INSTDIR\capikoma.exe",0'
  WriteRegStr HKCU "${URLKEY}\shell\open\command" "" '"$INSTDIR\capikoma.exe" "%1"'
  ; a .koma (a work, a chapter or pages to pass between people) opens Capikoma, which imports it
  WriteRegStr HKCU "Software\Classes\.koma" "" "Capikoma.koma"
  WriteRegStr HKCU "Software\Classes\Capikoma.koma" "" "Proyecto de Capikoma"
  WriteRegStr HKCU "Software\Classes\Capikoma.koma\DefaultIcon" "" '"$INSTDIR\capikoma.exe",0'
  WriteRegStr HKCU "Software\Classes\Capikoma.koma\shell\open\command" "" '"$INSTDIR\capikoma.exe" "%1"'
SectionEnd

Function .onInstSuccess
  ${If} $Passive == 1
  ${AndIf} $Restart == 1
    Exec '"$INSTDIR\capikoma.exe"'
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

; The app and its entries; the person's data (sign-in, settings, the models) stays.
Section "Uninstall"
  Delete "$INSTDIR\capikoma.exe"
  Delete "$INSTDIR\capikoma.exe.old"
  Delete "$INSTDIR\bundle.txt"
  Delete "$INSTDIR\capishot-cli.exe"
  Delete "$INSTDIR\capishot-cli.exe.old"
  Delete "$INSTDIR\onnxruntime.dll"
  Delete "$INSTDIR\onnxruntime.dll.old"
  Delete "$INSTDIR\DirectML.dll"
  Delete "$INSTDIR\DirectML.dll.old"
  RMDir /r "$INSTDIR\licenses"
  DeleteRegValue HKCU "${RUNKEY}" "${PRODUCT}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${URLKEY}"
  DeleteRegKey HKCU "Software\Classes\Capikoma.koma"
  DeleteRegKey HKCU "Software\Classes\.koma"
SectionEnd
