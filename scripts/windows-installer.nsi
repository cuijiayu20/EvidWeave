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
!define MUI_WELCOMEPAGE_TEXT "把研究问题、模型改动和实验结果放在一起。$\r$\n$\r$\n研脉将安装到当前用户的应用目录，并创建桌面和开始菜单快捷方式。升级前请退出研脉。$\r$\n$\r$\n安装后，可在「设置 → 命令行与 AI」开启命令行工具。"
!define MUI_WELCOMEPAGE_TITLE_3LINES
!insertmacro MUI_PAGE_WELCOME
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
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\EvidWeave"
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "研脉需要 64 位 Windows。"
        Abort
    ${EndIf}
FunctionEnd

Section "研脉"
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
    WriteUninstaller "$INSTDIR\Uninstall.exe"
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
    IfFileExists "$INSTDIR\.evidweave-cli.json" 0 clean
    ClearErrors
    ExecWait '"$INSTDIR\EvidWeave.exe" --remove-installed-cli' $0
    IfErrors failed
    StrCmp $0 0 clean
    failed:
        MessageBox MB_ICONSTOP "无法卸载命令行工具。请先关闭 rc-cli，在研脉设置中关闭命令行工具，再重试。" /SD IDOK
        Abort
    clean:
    ClearErrors
    Delete "$INSTDIR\EvidWeave.exe"
    IfErrors 0 +3
        MessageBox MB_ICONSTOP "请先关闭研脉再卸载。" /SD IDOK
        Abort
    Delete "$INSTDIR\resources\rc-cli.bin"
    Delete "$INSTDIR\resources\LICENSE"
    Delete "$INSTDIR\resources\python\rc\__init__.py"
    Delete "$INSTDIR\resources\python\rc\recorder.py"
    RMDir "$INSTDIR\resources\python\rc"
    RMDir "$INSTDIR\resources\python"
    RMDir "$INSTDIR\resources"
    Delete "$SMPROGRAMS\研脉.lnk"
    Delete "$DESKTOP\研脉.lnk"
    DeleteRegKey HKCU "${UNKEY}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
