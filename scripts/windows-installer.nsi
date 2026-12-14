Unicode True
RequestExecutionLevel user
ManifestDPIAware True
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"

!define PRODUCT "研脉 EvidWeave"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\EvidWeave"
Name "${PRODUCT}"
Caption "研脉 ${VERSION} 安装"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\EvidWeave"
InstallDirRegKey HKCU "${UNKEY}" "InstallLocation"
AllowSkipFiles off
Var OldDir
BrandingText "EvidWeave  ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "研脉 EvidWeave"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "研脉 · Windows 安装程序"
VIAddVersionKey "LegalCopyright" "EvidWeave contributors · MIT"
!define MUI_ICON "${APPICON}"
!define MUI_UNICON "${APPICON}"
!define MUI_WELCOMEPAGE_TITLE "安装研脉 ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "把研究问题、模型改动和实验结果放在一起。$\r$\n$\r$\n下一步可以选择安装位置。升级前，请先退出研脉并关闭正在运行的 rc-cli。$\r$\n$\r$\n安装后，可在「设置 → 命令行与 AI」开启命令行工具。"
!define MUI_WELCOMEPAGE_TITLE_3LINES
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "选择安装位置"
!define MUI_PAGE_HEADER_SUBTEXT "请选择研脉的程序文件夹。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "点击「浏览」或输入路径选择安装目录。升级默认沿用原位置。更换位置时，程序和已启用的命令行工具会迁移，工作区与研究数据保留在原处。"
!define MUI_DIRECTORYPAGE_TEXT_DESTINATION "安装文件夹"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckDestination
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "研脉已安装"
!define MUI_FINISHPAGE_TEXT "从开始菜单或桌面打开研脉。$\r$\n$\r$\n需要使用 rc-cli 时，在「设置 → 命令行与 AI」打开开关即可自动安装并配置 PATH。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\EvidWeave.exe"
!define MUI_FINISHPAGE_RUN_TEXT "现在打开研脉"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将卸载研脉及由研脉管理的命令行工具。工作区、研究项目与个人设置会保留。"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
    SetShellVarContext current
    ; NSIS resolves /D, the previous location and the default in that order.
    ; Only migrate a registered installation with the expected payload.
    ReadRegStr $OldDir HKCU "${UNKEY}" "InstallLocation"
    StrCmp $OldDir "" checked
    ReadRegStr $0 HKCU "${UNKEY}" "UninstallString"
    StrCmp $0 '"$OldDir\Uninstall.exe"' 0 unknown
    IfFileExists "$OldDir\Uninstall.exe" 0 unknown
    IfFileExists "$OldDir\EvidWeave.exe" 0 unknown
    IfFileExists "$OldDir\resources\rc-cli.bin" checked
    unknown:
        StrCpy $OldDir ""
    checked:
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "研脉需要 64 位 Windows。"
        Abort
    ${EndIf}
FunctionEnd

Function CheckDestination
    ; Prevent an upgrade from leaving a running copy or its CLI behind.
    StrCmp $OldDir "" check_new
    ClearErrors
    FileOpen $0 "$OldDir\EvidWeave.exe" a
    IfErrors busy
    FileClose $0
    StrCmp $INSTDIR $OldDir writable
    check_new:
    IfFileExists "$INSTDIR\EvidWeave.exe" occupied
    IfFileExists "$INSTDIR\Uninstall.exe" occupied
    IfFileExists "$INSTDIR\rc-cli.exe" occupied
    IfFileExists "$INSTDIR\.evidweave-cli.json" occupied
    IfFileExists "$INSTDIR\resources\*.*" occupied
    writable:
    ClearErrors
    CreateDirectory "$INSTDIR"
    IfErrors denied
    GetTempFileName $0 "$INSTDIR"
    IfErrors denied
    Delete "$0"
    Return
    busy:
        MessageBox MB_ICONSTOP "请先退出研脉，再继续升级。" /SD IDOK
        Abort
    occupied:
        MessageBox MB_ICONSTOP "该目录已有程序或资源文件。请选择专用的空文件夹，或沿用上次的研脉安装位置。" /SD IDOK
        Abort
    denied:
        MessageBox MB_ICONSTOP "无法写入所选目录。请选择当前用户可写的文件夹。" /SD IDOK
        Abort
FunctionEnd

; Never recursively remove a user-selected folder. Only retire our own files.
!macro RemoveAppFiles DIR
    Delete "${DIR}\EvidWeave.exe"
    Delete "${DIR}\resources\rc-cli.bin"
    Delete "${DIR}\resources\LICENSE"
    Delete "${DIR}\resources\python\rc\__init__.py"
    Delete "${DIR}\resources\python\rc\recorder.py"
    RMDir "${DIR}\resources\python\rc"
    RMDir "${DIR}\resources\python"
    RMDir "${DIR}\resources"
    Delete "${DIR}\Uninstall.exe"
    RMDir "${DIR}"
!macroend

Section "研脉"
    IfSilent 0 +2
    Call CheckDestination
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File "${BUNDLE}\EvidWeave.exe"
    SetOutPath "$INSTDIR\resources"
    File /oname=rc-cli.bin "${BUNDLE}\rc-cli.exe"
    File "${BUNDLE}\LICENSE"
    SetOutPath "$INSTDIR\resources\python\rc"
    File "${BUNDLE}\resources\python\rc\__init__.py"
    File "${BUNDLE}\resources\python\rc\recorder.py"
    SetOutPath "$INSTDIR"
    ClearErrors
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    IfErrors 0 +3
        MessageBox MB_ICONSTOP "无法写入卸载程序，请检查安装目录权限。" /SD IDOK
        Abort

    ; The new payload must be complete before retiring the previous install.
    StrCmp $OldDir "" register
    StrCmp $OldDir $INSTDIR register
    IfFileExists "$OldDir\.evidweave-cli.json" 0 retire
    ClearErrors
    ExecWait '"$INSTDIR\EvidWeave.exe" --move-installed-cli "$OldDir"' $0
    IfErrors move_failed
    StrCmp $0 0 retire
    move_failed:
        SetOutPath "$TEMP"
        !insertmacro RemoveAppFiles "$INSTDIR"
        MessageBox MB_ICONSTOP "命令行工具迁移失败。请关闭 rc-cli，检查原安装目录后重试。" /SD IDOK
        Abort
    retire:
        !insertmacro RemoveAppFiles "$OldDir"
    register:
    WriteRegStr HKCU "${UNKEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNKEY}" "Publisher" "EvidWeave"
    WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\EvidWeave.exe"
    WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
    CreateShortcut "$SMPROGRAMS\研脉.lnk" "$INSTDIR\EvidWeave.exe"
    CreateShortcut "$DESKTOP\研脉.lnk" "$INSTDIR\EvidWeave.exe"
    IfFileExists "$INSTDIR\.evidweave-cli.json" 0 done
    ExecWait '"$INSTDIR\EvidWeave.exe" --refresh-installed-cli' $0
    ${If} $0 != 0
        MessageBox MB_ICONEXCLAMATION "CLI 暂时无法更新。请退出正在运行的命令，并到「设置 → 命令行与 AI」点击修复。" /SD IDOK
    ${EndIf}
    done:
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ReadRegStr $1 HKCU "${UNKEY}" "InstallLocation"
    StrCmp $1 "$INSTDIR" +2 0
    Abort
    IfFileExists "$INSTDIR\EvidWeave.exe" 0 clean
    ClearErrors
    FileOpen $0 "$INSTDIR\EvidWeave.exe" a
    IfErrors 0 +3
        MessageBox MB_ICONSTOP "请先关闭研脉再卸载。" /SD IDOK
        Abort
    FileClose $0
    IfFileExists "$INSTDIR\.evidweave-cli.json" 0 clean
    ClearErrors
    ExecWait '"$INSTDIR\EvidWeave.exe" --remove-installed-cli' $0
    IfErrors failed
    StrCmp $0 0 clean
    failed:
        MessageBox MB_ICONSTOP "无法卸载命令行工具。请先关闭 rc-cli，在研脉设置中关闭命令行工具，再重试。" /SD IDOK
        Abort
    clean:
    SetOutPath "$TEMP"
    !insertmacro RemoveAppFiles "$INSTDIR"
    Delete "$SMPROGRAMS\研脉.lnk"
    Delete "$DESKTOP\研脉.lnk"
    DeleteRegKey HKCU "${UNKEY}"
SectionEnd
