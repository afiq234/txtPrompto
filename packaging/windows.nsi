; The Windows installer. One click, no questions, no administrator: it copies
; txtPromto into the person's own programs, adds shortcuts and opens it.
;
;   makensis -DVERSION=0.2.0 -DEXE=…\txtpromto.exe -DOUT=…\Setup.exe packaging/windows.nsi
;
; The app updates itself with the same file: /S shows nothing, /UPDATE leaves
; the shortcuts as they are, /RESTART opens the app again. See src/upgrade.rs.

Unicode true
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!cd "${__FILEDIR__}/.."

!define APP "txtPromto"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
BrandingText "${APP} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${APP}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${APP} Setup"
VIAddVersionKey LegalCopyright "${APP} contributors"

!define MUI_ICON "assets/icon/icon.ico"
!define MUI_UNICON "assets/icon/icon.ico"
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Installed"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updating
Var Restart

; Sets $0 to 1 while a program runs from the folder: Windows then refuses to
; open its file for writing.
!macro IN_USE
    StrCpy $0 0
    ${If} ${FileExists} "$INSTDIR\${APP}.exe"
        ClearErrors
        FileOpen $1 "$INSTDIR\${APP}.exe" a
        ${If} ${Errors}
            StrCpy $0 1
        ${Else}
            FileClose $1
        ${EndIf}
    ${EndIf}
!macroend

; Wait until the app has closed. When a person is watching, ask it to close.
!macro WAIT_FOR_APP UN
Function ${UN}WaitForApp
    StrCpy $2 0
    ${Do}
        !insertmacro IN_USE
        ${If} $0 == 0
            Return
        ${EndIf}
        ${IfNot} ${Silent}
            ${If} $2 == 0
                DetailPrint "Closing ${APP}"
                nsExec::Exec 'taskkill /IM "${APP}.exe"'
                Pop $1
            ${ElseIf} $2 == 20
                nsExec::Exec 'taskkill /F /IM "${APP}.exe"'
                Pop $1
            ${EndIf}
        ${EndIf}
        Sleep 500
        IntOp $2 $2 + 1
    ${LoopUntil} $2 >= 120
FunctionEnd
!macroend
!insertmacro WAIT_FOR_APP ""
!insertmacro WAIT_FOR_APP "un."

Function .onInit
    ${GetParameters} $9
    StrCpy $Updating 1
    ClearErrors
    ${GetOptions} $9 "/UPDATE" $0
    ${If} ${Errors}
        StrCpy $Updating 0
    ${EndIf}
    StrCpy $Restart 1
    ClearErrors
    ${GetOptions} $9 "/RESTART" $0
    ${If} ${Errors}
        StrCpy $Restart 0
    ${EndIf}
FunctionEnd

Section
    Call WaitForApp
    !insertmacro IN_USE
    ${If} $0 == 1
        ; Another window is still open. The app tries again next time.
        ${IfNot} ${Silent}
            MessageBox MB_OK|MB_ICONEXCLAMATION "${APP} is still open. Close it, then run this again."
        ${EndIf}
        ${If} $Restart == 1
            Exec '"$INSTDIR\${APP}.exe"'
        ${EndIf}
        SetErrorLevel 2
        Quit
    ${EndIf}

    SetOutPath "$INSTDIR"
    File "/oname=${APP}.exe" "${EXE}"
    File "vendor/pdfium/windows-x86_64/pdfium.dll"
    File "/oname=pdfium-LICENSE.txt" "vendor/pdfium/LICENSE"
    WriteUninstaller "$INSTDIR\Uninstall.exe"

    ${If} $Updating == 0
        CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${APP}.exe"
        CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${APP}.exe"
    ${EndIf}

    WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
    WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${APP}.exe"
    WriteRegStr HKCU "${KEY}" "Publisher" "${APP}"
    WriteRegStr HKCU "${KEY}" "URLInfoAbout" "https://github.com/afiq234/txtPrompto"
    WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0

    ${IfNot} ${Silent}
    ${OrIf} $Restart == 1
        Exec '"$INSTDIR\${APP}.exe"'
    ${EndIf}
SectionEnd


Section "Uninstall"
    Call un.WaitForApp
    Delete "$INSTDIR\${APP}.exe"
    Delete "$INSTDIR\pdfium.dll"
    Delete "$INSTDIR\pdfium-LICENSE.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\${APP}.lnk"
    Delete "$DESKTOP\${APP}.lnk"
    RMDir /r "$LOCALAPPDATA\txtpromto\updates"
    DeleteRegKey HKCU "${KEY}"
    ; Settings and notes stay in $LOCALAPPDATA\txtpromto.
SectionEnd
