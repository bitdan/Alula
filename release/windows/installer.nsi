; Native current-user installation. Updater invocations use /S and /D=<installation directory>.
Unicode true
RequestExecutionLevel user
; DPI-aware, so Windows does not stretch the installer on scaled displays and blur its text. NSIS
; keeps the checkboxes on the components page at 16 pixels.
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "Sections.nsh"
!include "FileFunc.nsh"

Name "Alula"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\alula"
InstallDirRegKey HKCU "Software\Alula" "InstallDir"
Icon "${SOURCE}\winc.ico"
UninstallIcon "${SOURCE}\winc.ico"
VIProductVersion "${VIVERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "Alula"
VIAddVersionKey /LANG=1033 "FileDescription" "Alula installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "DEEIX"
!ifdef SIGN_SCRIPT
  !uninstfinalize 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "${SIGN_SCRIPT}" -FilePath "%1"' = 0
!endif
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SOURCE}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\alula.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

; The optional section that lists alula under the supported file types.
LangString FileTypesSection ${LANG_ENGLISH} "Associate file types"
LangString FileTypesSection ${LANG_SIMPCHINESE} "关联文件类型"
LangString FileTypesSection ${LANG_TRADCHINESE} "關聯檔案類型"
LangString FileTypesText ${LANG_ENGLISH} "Lists Alula among the programs for source and text files. A type opened with Alula by default then shows its own document icon. Windows may ask once which program to use for these files."
LangString FileTypesText ${LANG_SIMPCHINESE} "把 Alula 列为源代码和文本文件的可选程序。设为默认程序的类型会显示各自的文档图标。Windows 可能会询问一次用哪个程序打开这些文件。"
LangString FileTypesText ${LANG_TRADCHINESE} "把 Alula 列為原始碼和文字檔案的可選程式。設為預設程式的類型會顯示各自的文件圖示。Windows 可能會詢問一次要用哪個程式開啟這些檔案。"

; The optional section that adds alula to the Explorer context menu.
LangString ContextMenuSection ${LANG_ENGLISH} "Explorer context menu"
LangString ContextMenuSection ${LANG_SIMPCHINESE} "资源管理器右键菜单"
LangString ContextMenuSection ${LANG_TRADCHINESE} "檔案總管右鍵選單"
LangString ContextMenuText ${LANG_ENGLISH} "Adds Open with Alula to the context menu of files and Open in Alula to that of folders. It can be turned off later in Alula's settings."
LangString ContextMenuText ${LANG_SIMPCHINESE} "在文件的右键菜单中加入“通过 Alula 打开”，在文件夹的右键菜单中加入“在 Alula 中打开”。之后可以在 Alula 的设置中关闭。"
LangString ContextMenuText ${LANG_TRADCHINESE} "在檔案的右鍵選單中加入「透過 Alula 開啟」，在資料夾的右鍵選單中加入「在 Alula 中開啟」。之後可以在 Alula 的設定中關閉。"

; Explorer context menu labels, in the installer's language.
LangString OpenFileVerb ${LANG_ENGLISH} "Open with Alula"
LangString OpenFileVerb ${LANG_SIMPCHINESE} "通过 Alula 打开"
LangString OpenFileVerb ${LANG_TRADCHINESE} "透過 Alula 開啟"
LangString OpenFolderVerb ${LANG_ENGLISH} "Open in Alula"
LangString OpenFolderVerb ${LANG_SIMPCHINESE} "在 Alula 中打开"
LangString OpenFolderVerb ${LANG_TRADCHINESE} "在 Alula 中開啟"

; Asked while Alula runs from the installation folder (see WaitForWinc).
LangString WincRunning ${LANG_ENGLISH} "Alula is running. Close all Alula windows and try again."
LangString WincRunning ${LANG_SIMPCHINESE} "Alula 正在运行。请关闭所有 Alula 窗口后重试。"
LangString WincRunning ${LANG_TRADCHINESE} "Alula 正在執行。請關閉所有 Alula 視窗後重試。"

; Types alula can open, listed under Applications\alula.exe\SupportedTypes: alula appears in
; "Open with" > "Choose another app" for them. Nothing is written under the types themselves unless
; the optional file types section is selected, so Windows keeps their default program and icon and
; does not ask which program to use; scripts still run on double-click. Keep this list the same as
; FileTypes in installer.wxs.
; Registry keys ignore case; upper case gives the "JSON File" name the shell shows for a type.
; The second argument names the type's document icon in the icons folder (release/windows/icons).
!macro ForEachFileType Action
  !insertmacro ${Action} ADA code
  !insertmacro ${Action} ADB code
  !insertmacro ${Action} ADOC text
  !insertmacro ${Action} ADS code
  !insertmacro ${Action} ASCIIDOC text
  !insertmacro ${Action} ASD code
  !insertmacro ${Action} ASH script
  !insertmacro ${Action} ASL code
  !insertmacro ${Action} ASM code
  !insertmacro ${Action} ASTRO markup
  !insertmacro ${Action} ATOM markup
  !insertmacro ${Action} AWK script
  !insertmacro ${Action} AXAML markup
  !insertmacro ${Action} BAS code
  !insertmacro ${Action} BASH script
  !insertmacro ${Action} BAZEL python
  !insertmacro ${Action} BB code
  !insertmacro ${Action} BIB markup
  !insertmacro ${Action} BZL python
  !insertmacro ${Action} C c
  !insertmacro ${Action} CADDYFILE config
  !insertmacro ${Action} CC c
  !insertmacro ${Action} CFG config
  !insertmacro ${Action} CJ code
  !insertmacro ${Action} CJS javascript
  !insertmacro ${Action} CL code
  !insertmacro ${Action} CLJ code
  !insertmacro ${Action} CLJC code
  !insertmacro ${Action} CLJS code
  !insertmacro ${Action} CLS markup
  !insertmacro ${Action} CMAKE code
  !insertmacro ${Action} CODE-WORKSPACE project
  !insertmacro ${Action} COMP code
  !insertmacro ${Action} CONF config
  !insertmacro ${Action} CPP c
  !insertmacro ${Action} CPPM c
  !insertmacro ${Action} CS code
  !insertmacro ${Action} CSPROJ markup
  !insertmacro ${Action} CSS style
  !insertmacro ${Action} CSV table
  !insertmacro ${Action} CSX code
  !insertmacro ${Action} CTS typescript
  !insertmacro ${Action} CU c
  !insertmacro ${Action} CUE code
  !insertmacro ${Action} CUH c
  !insertmacro ${Action} CXX c
  !insertmacro ${Action} D code
  !insertmacro ${Action} DART code
  !insertmacro ${Action} DESKTOP config
  !insertmacro ${Action} DI code
  !insertmacro ${Action} DIFF text
  !insertmacro ${Action} DOCKERFILE config
  !insertmacro ${Action} DPK code
  !insertmacro ${Action} DPR code
  !insertmacro ${Action} DTS code
  !insertmacro ${Action} DTSI code
  !insertmacro ${Action} DTX markup
  !insertmacro ${Action} EDN code
  !insertmacro ${Action} EL code
  !insertmacro ${Action} ELM code
  !insertmacro ${Action} ENV config
  !insertmacro ${Action} EPUB text
  !insertmacro ${Action} ERL code
  !insertmacro ${Action} ESCRIPT code
  !insertmacro ${Action} ETS code
  !insertmacro ${Action} EX code
  !insertmacro ${Action} EXS code
  !insertmacro ${Action} F code
  !insertmacro ${Action} F03 code
  !insertmacro ${Action} F08 code
  !insertmacro ${Action} F18 code
  !insertmacro ${Action} F77 code
  !insertmacro ${Action} F90 code
  !insertmacro ${Action} F95 code
  !insertmacro ${Action} FISH script
  !insertmacro ${Action} FOR code
  !insertmacro ${Action} FRAG code
  !insertmacro ${Action} FS code
  !insertmacro ${Action} FSI code
  !insertmacro ${Action} FSPROJ markup
  !insertmacro ${Action} FSX code
  !insertmacro ${Action} FX code
  !insertmacro ${Action} FXH code
  !insertmacro ${Action} G4 code
  !insertmacro ${Action} GAWK script
  !insertmacro ${Action} GD code
  !insertmacro ${Action} GEMSPEC code
  !insertmacro ${Action} GEOJSON json
  !insertmacro ${Action} GEOM code
  !insertmacro ${Action} GLEAM code
  !insertmacro ${Action} GLSL code
  !insertmacro ${Action} GO go
  !insertmacro ${Action} GODOT config
  !insertmacro ${Action} GQL code
  !insertmacro ${Action} GRADLE code
  !insertmacro ${Action} GRAPHQL code
  !insertmacro ${Action} GRAPHQLS code
  !insertmacro ${Action} GROOVY code
  !insertmacro ${Action} H c
  !insertmacro ${Action} HAML markup
  !insertmacro ${Action} HANDLEBARS markup
  !insertmacro ${Action} HBS markup
  !insertmacro ${Action} HCL code
  !insertmacro ${Action} HH c
  !insertmacro ${Action} HLSL code
  !insertmacro ${Action} HLSLI code
  !insertmacro ${Action} HPP c
  !insertmacro ${Action} HRL code
  !insertmacro ${Action} HS code
  !insertmacro ${Action} HSC code
  !insertmacro ${Action} HTM markup
  !insertmacro ${Action} HTML markup
  !insertmacro ${Action} HTTP code
  !insertmacro ${Action} HXX c
  !insertmacro ${Action} INF config
  !insertmacro ${Action} INI config
  !insertmacro ${Action} INL c
  !insertmacro ${Action} INO c
  !insertmacro ${Action} IPP c
  !insertmacro ${Action} IPR project
  !insertmacro ${Action} IXX c
  !insertmacro ${Action} J2 markup
  !insertmacro ${Action} JAI code
  !insertmacro ${Action} JAVA code
  !insertmacro ${Action} JBUILDER code
  !insertmacro ${Action} JINJA markup
  !insertmacro ${Action} JINJA2 markup
  !insertmacro ${Action} JL code
  !insertmacro ${Action} JQ code
  !insertmacro ${Action} JS javascript
  !insertmacro ${Action} JSON json
  !insertmacro ${Action} JSON5 json
  !insertmacro ${Action} JSONC json
  !insertmacro ${Action} JSONL json
  !insertmacro ${Action} JSX javascript
  !insertmacro ${Action} JUST script
  !insertmacro ${Action} KDL config
  !insertmacro ${Action} KML markup
  !insertmacro ${Action} KSH script
  !insertmacro ${Action} KT code
  !insertmacro ${Action} KTS code
  !insertmacro ${Action} LEAN code
  !insertmacro ${Action} LESS style
  !insertmacro ${Action} LIQUID markup
  !insertmacro ${Action} LISP code
  !insertmacro ${Action} LL code
  !insertmacro ${Action} LOG text
  !insertmacro ${Action} LPR code
  !insertmacro ${Action} LSP code
  !insertmacro ${Action} LTX markup
  !insertmacro ${Action} LUA code
  !insertmacro ${Action} LUAU code
  !insertmacro ${Action} M code
  !insertmacro ${Action} MAK script
  !insertmacro ${Action} MARKDOWN markdown
  !insertmacro ${Action} MBT code
  !insertmacro ${Action} MBTI code
  !insertmacro ${Action} MD markdown
  !insertmacro ${Action} MDOWN markdown
  !insertmacro ${Action} MDX markdown
  !insertmacro ${Action} MERMAID code
  !insertmacro ${Action} MJS javascript
  !insertmacro ${Action} MK script
  !insertmacro ${Action} MKD markdown
  !insertmacro ${Action} MKDN markdown
  !insertmacro ${Action} ML code
  !insertmacro ${Action} MLI code
  !insertmacro ${Action} MLL code
  !insertmacro ${Action} MLY code
  !insertmacro ${Action} MM code
  !insertmacro ${Action} MMD code
  !insertmacro ${Action} MTS typescript
  !insertmacro ${Action} MUSTACHE markup
  !insertmacro ${Action} NASM code
  !insertmacro ${Action} NDJSON json
  !insertmacro ${Action} NGINX config
  !insertmacro ${Action} NIM code
  !insertmacro ${Action} NIMBLE code
  !insertmacro ${Action} NIMS code
  !insertmacro ${Action} NIX code
  !insertmacro ${Action} NJK markup
  !insertmacro ${Action} NOMAD code
  !insertmacro ${Action} NU script
  !insertmacro ${Action} NUNJUCKS markup
  !insertmacro ${Action} NUSPEC markup
  !insertmacro ${Action} ODIN code
  !insertmacro ${Action} PAS code
  !insertmacro ${Action} PATCH text
  !insertmacro ${Action} PDF text
  !insertmacro ${Action} PHP code
  !insertmacro ${Action} PHP3 code
  !insertmacro ${Action} PHP4 code
  !insertmacro ${Action} PHP5 code
  !insertmacro ${Action} PHP8 code
  !insertmacro ${Action} PHPS code
  !insertmacro ${Action} PHTML code
  !insertmacro ${Action} PL code
  !insertmacro ${Action} PLG code
  !insertmacro ${Action} PLIST markup
  !insertmacro ${Action} PM code
  !insertmacro ${Action} POD code
  !insertmacro ${Action} PODSPEC code
  !insertmacro ${Action} PP code
  !insertmacro ${Action} PRISMA code
  !insertmacro ${Action} PROLOG code
  !insertmacro ${Action} PROPERTIES config
  !insertmacro ${Action} PROPS markup
  !insertmacro ${Action} PROTO code
  !insertmacro ${Action} PS1 script
  !insertmacro ${Action} PSD1 script
  !insertmacro ${Action} PSGI code
  !insertmacro ${Action} PSM1 script
  !insertmacro ${Action} PXD python
  !insertmacro ${Action} PY python
  !insertmacro ${Action} PYI python
  !insertmacro ${Action} PYX python
  !insertmacro ${Action} R code
  !insertmacro ${Action} RAKE code
  !insertmacro ${Action} RB code
  !insertmacro ${Action} RBI code
  !insertmacro ${Action} REST code
  !insertmacro ${Action} RESX markup
  !insertmacro ${Action} RKT code
  !insertmacro ${Action} ROCKSPEC code
  !insertmacro ${Action} RPROFILE code
  !insertmacro ${Action} RQ code
  !insertmacro ${Action} RS rust
  !insertmacro ${Action} RSS markup
  !insertmacro ${Action} RST text
  !insertmacro ${Action} S code
  !insertmacro ${Action} SASS style
  !insertmacro ${Action} SBT code
  !insertmacro ${Action} SC code
  !insertmacro ${Action} SCALA code
  !insertmacro ${Action} SCM code
  !insertmacro ${Action} SCSS style
  !insertmacro ${Action} SERVICE config
  !insertmacro ${Action} SH script
  !insertmacro ${Action} SLD code
  !insertmacro ${Action} SOL code
  !insertmacro ${Action} SPARQL code
  !insertmacro ${Action} SQL code
  !insertmacro ${Action} SS code
  !insertmacro ${Action} STAR python
  !insertmacro ${Action} STORYBOARD markup
  !insertmacro ${Action} STY markup
  !insertmacro ${Action} SUBLIME-PROJECT project
  !insertmacro ${Action} SV code
  !insertmacro ${Action} SVELTE markup
  !insertmacro ${Action} SVG markup
  !insertmacro ${Action} SVH code
  !insertmacro ${Action} SWIFT code
  !insertmacro ${Action} T code
  !insertmacro ${Action} TAB table
  !insertmacro ${Action} TARGETS markup
  !insertmacro ${Action} TCL code
  !insertmacro ${Action} TESC code
  !insertmacro ${Action} TESE code
  !insertmacro ${Action} TEX markup
  !insertmacro ${Action} TEXTILE markup
  !insertmacro ${Action} TF code
  !insertmacro ${Action} TFTEST code
  !insertmacro ${Action} TFVARS code
  !insertmacro ${Action} THRIFT code
  !insertmacro ${Action} TK code
  !insertmacro ${Action} TOML config
  !insertmacro ${Action} TPP c
  !insertmacro ${Action} TRES config
  !insertmacro ${Action} TS typescript
  !insertmacro ${Action} TSCN config
  !insertmacro ${Action} TSV table
  !insertmacro ${Action} TSX typescript
  !insertmacro ${Action} TXT text
  !insertmacro ${Action} TYP code
  !insertmacro ${Action} V code
  !insertmacro ${Action} VALA code
  !insertmacro ${Action} VAPI code
  !insertmacro ${Action} VB code
  !insertmacro ${Action} VBPROJ markup
  !insertmacro ${Action} VCXPROJ markup
  !insertmacro ${Action} VERT code
  !insertmacro ${Action} VH code
  !insertmacro ${Action} VHD code
  !insertmacro ${Action} VHDL code
  !insertmacro ${Action} VIM script
  !insertmacro ${Action} VUE markup
  !insertmacro ${Action} WAST code
  !insertmacro ${Action} WAT code
  !insertmacro ${Action} WEBMANIFEST json
  !insertmacro ${Action} WGSL code
  !insertmacro ${Action} WINC-PROJECT project
  !insertmacro ${Action} WSDL markup
  !insertmacro ${Action} WXML markup
  !insertmacro ${Action} WXS code
  !insertmacro ${Action} WXSS style
  !insertmacro ${Action} XAML markup
  !insertmacro ${Action} XCSCHEME markup
  !insertmacro ${Action} XHTML markup
  !insertmacro ${Action} XIB markup
  !insertmacro ${Action} XML markup
  !insertmacro ${Action} XSD markup
  !insertmacro ${Action} XSL markup
  !insertmacro ${Action} XSLT markup
  !insertmacro ${Action} YAML config
  !insertmacro ${Action} YML config
  !insertmacro ${Action} ZIG code
  !insertmacro ${Action} ZON code
  !insertmacro ${Action} ZSH script
!macroend

; Types earlier versions registered: unregistered on install and uninstall, so upgrading also repairs
; them. Installing over an older version leaves its registry entries for types no longer listed.
!macro ForEachRetiredFileType Action
  !insertmacro ${Action} BAT file
  !insertmacro ${Action} CMD file
!macroend

; The alula.<type> ProgID is not listed under any type. Earlier versions listed it in the type's
; OpenWithProgids, and a user who then chose alula as the default program has a choice that names
; this ProgID; keeping it keeps that choice working.
; The ProgID carries the type's own document icon. Explorer shows it for a type whose chosen program
; is this ProgID; a choice made through "Open with" names alula.exe instead and shows the plain
; document icon of Applications\alula.exe, not the program icon.
!macro RegisterFileType Type Icon
  WriteRegStr HKCU "Software\Classes\Applications\alula.exe\SupportedTypes" ".${Type}" ""
  WriteRegStr HKCU "Software\Classes\alula.${Type}" "" "${Type} File"
  WriteRegStr HKCU "Software\Classes\alula.${Type}\DefaultIcon" "" "$INSTDIR\icons\${Icon}.ico"
  WriteRegStr HKCU "Software\Classes\alula.${Type}\shell\open\command" "" '"$INSTDIR\alula.exe" "%1"'
!macroend

; Earlier versions added "Open with Alula" to each type under SystemFileAssociations. The context
; menu is now one entry for all files (RegisterContextMenu), so the per-type verbs are removed.
!macro RemoveFileTypeVerb Type Icon
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${Type}\shell\alula"
  DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.${Type}\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.${Type}"
!macroend

; Removes the entry earlier versions added to the type's OpenWithProgids. A new handler listed there
; makes Windows ask which program to use the next time such a file is opened.
!macro UnlistFileType Type Icon
  DeleteRegValue HKCU "Software\Classes\.${Type}\OpenWithProgids" "alula.${Type}"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${Type}\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${Type}"
!macroend

; Lists the ProgID under the type, on the user's request (the optional "file types" section). The
; type's default program is not changed; choosing alula for it then shows the type's document icon.
!macro ListFileType Type Icon
  WriteRegStr HKCU "Software\Classes\.${Type}\OpenWithProgids" "alula.${Type}" ""
!macroend

!macro UnregisterFileType Type Icon
  !insertmacro RemoveFileTypeVerb ${Type} ${Icon}
  !insertmacro UnlistFileType ${Type} ${Icon}
  DeleteRegKey HKCU "Software\Classes\alula.${Type}"
!macroend

; .winc-project is the project file shared with Winc: the extension opens with alula by default unless
; another program, such as an installed Winc, already claims it.
!macro RegisterProjectType
  ReadRegStr $0 HKCU "Software\Classes\.winc-project" ""
  StrCmp $0 "" 0 +2
    WriteRegStr HKCU "Software\Classes\.winc-project" "" "alula.WINC-PROJECT"
!macroend

; Removes the default program only while it is still alula.
!macro UnregisterProjectType
  ReadRegStr $0 HKCU "Software\Classes\.winc-project" ""
  StrCmp $0 "alula.WINC-PROJECT" 0 +2
    DeleteRegValue HKCU "Software\Classes\.winc-project" ""
  DeleteRegKey /ifempty HKCU "Software\Classes\.winc-project"
!macroend

; "Open in Alula" on a folder and on the empty space inside one (also the desktop); %V is that folder.
!macro RegisterFolderVerb Key
  WriteRegStr HKCU "Software\Classes\${Key}\shell\alula" "" "$(OpenFolderVerb)"
  WriteRegStr HKCU "Software\Classes\${Key}\shell\alula" "Icon" "$INSTDIR\alula.exe,0"
  WriteRegStr HKCU "Software\Classes\${Key}\shell\alula\command" "" '"$INSTDIR\alula.exe" "%V"'
!macroend

!macro UnregisterFolderVerb Key
  DeleteRegKey HKCU "Software\Classes\${Key}\shell\alula"
!macroend

; The Explorer context menu: one "Open with Alula" for every file, under the * class, which leaves
; each type's default program alone, and "Open in Alula" on a folder and on the empty space inside
; one (also the desktop), where %V is that folder. Windows 11 shows them under "Show more options".
; Alula's settings write the same keys, so the entries can be turned off and on there.
!macro RegisterContextMenu
  WriteRegStr HKCU "Software\Classes\*\shell\alula" "" "$(OpenFileVerb)"
  WriteRegStr HKCU "Software\Classes\*\shell\alula" "Icon" "$INSTDIR\alula.exe,0"
  WriteRegStr HKCU "Software\Classes\*\shell\alula\command" "" '"$INSTDIR\alula.exe" "%1"'
  !insertmacro RegisterFolderVerb "Directory"
  !insertmacro RegisterFolderVerb "Directory\Background"
!macroend

!macro UnregisterContextMenu
  DeleteRegKey HKCU "Software\Classes\*\shell\alula"
  !insertmacro UnregisterFolderVerb "Directory"
  !insertmacro UnregisterFolderVerb "Directory\Background"
!macroend

; The alula: URL scheme: alula://file/<absolute path>[:line[:column]] opens a file or folder in alula,
; which receives the whole link as its argument.
!macro RegisterUrlScheme
  WriteRegStr HKCU "Software\Classes\alula" "" "URL:Alula"
  WriteRegStr HKCU "Software\Classes\alula" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\alula\DefaultIcon" "" "$INSTDIR\alula.exe,0"
  WriteRegStr HKCU "Software\Classes\alula\shell\open\command" "" '"$INSTDIR\alula.exe" "%1"'
!macroend

; SHCNE_ASSOCCHANGED: the shell refreshes its icons and "Open with" lists.
!macro NotifyAssociationsChanged
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; Adds the command-line launchers to the user's Path or removes them. A failure leaves alula usable.
!macro UpdateUserPath ACTION
  InitPluginsDir
  File "/oname=$PLUGINSDIR\path.ps1" "${SOURCE}\path.ps1"
  nsExec::Exec 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$PLUGINSDIR\path.ps1" -Action ${ACTION} -Directory "$INSTDIR\bin"'
  Pop $0
!macroend

; Sets the error flag when NAME in the installation folder cannot be opened for writing, as while
; it runs.
!macro CheckClosed NAME
  IfFileExists "$INSTDIR\${NAME}" 0 +3
    FileOpen $0 "$INSTDIR\${NAME}" a
    FileClose $0
!macroend

; Requests a graceful close (WM_CLOSE) for every Alula window running from $INSTDIR, then waits
; briefly for alula.exe and winc-pty.exe to exit. Never force-kills: if Alula stays open (for
; example, waiting on an unsaved-file or busy-terminal prompt), WaitForWinc falls back to asking
; the user to close Alula manually.
!macro RequestCloseWinc
  System::Call 'Kernel32::SetEnvironmentVariable(t "WINC_CLOSE_DIR", t "$INSTDIR")'
  nsExec::Exec 'powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$$d = [IO.Path]::GetFullPath($$env:WINC_CLOSE_DIR).TrimEnd([char]92) + [char]92; $$sent = New-Object System.Collections.Generic.HashSet[IntPtr]; $$deadline = [DateTime]::UtcNow.AddSeconds(5); while ([DateTime]::UtcNow -lt $$deadline) { $$alula = @(Get-Process -Name alula -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith($$d, [StringComparison]::OrdinalIgnoreCase) }); foreach ($$p in $$alula) { if ($$p.MainWindowHandle -ne [IntPtr]::Zero -and $$sent.Add($$p.MainWindowHandle)) { $$null = $$p.CloseMainWindow() } }; $$alive = @(Get-Process -Name alula,winc-pty -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith($$d, [StringComparison]::OrdinalIgnoreCase) }); if ($$alive.Count -eq 0) { break }; Start-Sleep -Milliseconds 200 }"'
  Pop $0
  System::Call 'Kernel32::SetEnvironmentVariable(t "WINC_CLOSE_DIR", p 0)'
!macroend

; While Alula runs from the installation folder, alula.exe and winc-pty.exe stay open: File would
; stop on them with an error, or skip them in a silent installation and leave a mix of versions,
; and Delete would leave them behind. First ask running Alula windows in $INSTDIR to close
; gracefully and wait up to 5 s; if either executable is still locked, a silent run waits up to
; another 5 s and fails before changing anything, while an interactive run asks the user to close
; Alula and retry.
!macro WaitForWinc UN
  Function ${UN}WaitForWinc
    ClearErrors
    !insertmacro CheckClosed "alula.exe"
    !insertmacro CheckClosed "winc-pty.exe"
    IfErrors 0 closed
    !insertmacro RequestCloseWinc
    StrCpy $1 0
    check:
      ClearErrors
      !insertmacro CheckClosed "alula.exe"
      !insertmacro CheckClosed "winc-pty.exe"
      IfErrors 0 closed
      IfSilent 0 ask
      IntOp $1 $1 + 1
      IntCmp $1 20 ask
      Sleep 250
      Goto check
    ask:
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(WincRunning)" /SD IDCANCEL IDRETRY check
      Abort
    closed:
  FunctionEnd
!macroend
!insertmacro WaitForWinc ""
!insertmacro WaitForWinc "un."

; These files belong to processes that exit shortly after alula does, so they can still be open:
; winc-watch inside a WSL distribution, OpenConsole.exe and conpty.dll with a closing terminal.
; Waits up to 5 s; a file that stays open keeps the old copy until the next update.
!macro InstallRetrying NAME
  !define /redef RETRY ${__COUNTER__}
  SetOverwrite try
  StrCpy $1 0
  retry_install_${RETRY}:
    ClearErrors
    File "${SOURCE}\${NAME}"
    IfErrors 0 retry_installed_${RETRY}
    IntOp $1 $1 + 1
    IntCmp $1 20 retry_installed_${RETRY}
    Sleep 250
    Goto retry_install_${RETRY}
  retry_installed_${RETRY}:
  SetOverwrite on
!macroend

!macro DeleteRetrying NAME
  !define /redef RETRY ${__COUNTER__}
  StrCpy $1 0
  retry_delete_${RETRY}:
    Delete "$INSTDIR\${NAME}"
    IfFileExists "$INSTDIR\${NAME}" 0 retry_deleted_${RETRY}
    IntOp $1 $1 + 1
    IntCmp $1 20 retry_deleted_${RETRY}
    Sleep 250
    Goto retry_delete_${RETRY}
  retry_deleted_${RETRY}:
!macroend

Section "Alula" SEC_MAIN
  SectionIn RO
  Call WaitForWinc
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  ; One opened after WaitForWinc fails the installation instead of being skipped.
  AllowSkipFiles off
  File "${SOURCE}\alula.exe"
  File "${SOURCE}\winc-pty.exe"
  AllowSkipFiles on
  !insertmacro InstallRetrying "OpenConsole.exe"
  !insertmacro InstallRetrying "conpty.dll"
  !insertmacro InstallRetrying "winc-watch"
  ; Earlier versions installed the remote servers here; alula now downloads the one a host needs.
  Delete "$INSTDIR\winc-server-Linux-x86_64"
  Delete "$INSTDIR\winc-server-Linux-aarch64"
  Delete "$INSTDIR\winc-server-Darwin-arm64"
  Delete "$INSTDIR\winc-server-Darwin-x86_64"
  Delete "$INSTDIR\winc-server-Windows-x86_64"
  Delete "$INSTDIR\winc-server-Windows-aarch64"
  File "${SOURCE}\winc.ico"
  File "${SOURCE}\LICENSE"
  File "${SOURCE}\NOTICE"
  File "${SOURCE}\nsis\winc-installation"
  SetOutPath "$INSTDIR\bin"
  File "${SOURCE}\bin\alula"
  File "${SOURCE}\bin\alula.cmd"
  SetOutPath "$INSTDIR\icons"
  File "${SOURCE}\icons\*.ico"
  SetOutPath "$INSTDIR"
  !insertmacro UpdateUserPath "Add"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Alula" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "DisplayName" "Alula"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "Publisher" "Alula"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "DisplayIcon" "$INSTDIR\winc.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "QuietUninstallString" '$\"$INSTDIR\uninstall.exe$\" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "NoRepair" 1
  ; The Start menu shows a shortcut's file name, and creating Alula.lnk over an existing alula.lnk
  ; keeps the existing file name, so any shortcut of that name is removed first.
  Delete "$SMPROGRAMS\alula.lnk"
  CreateShortcut "$SMPROGRAMS\Alula.lnk" "$INSTDIR\alula.exe" "" "$INSTDIR\winc.ico"
  WriteRegStr HKCU "Software\Classes\Applications\alula.exe" "FriendlyAppName" "Alula"
  WriteRegStr HKCU "Software\Classes\Applications\alula.exe\DefaultIcon" "" "$INSTDIR\icons\file.ico"
  WriteRegStr HKCU "Software\Classes\Applications\alula.exe\shell\open\command" "" '"$INSTDIR\alula.exe" "%1"'
  !insertmacro ForEachRetiredFileType UnregisterFileType
  !insertmacro ForEachFileType UnlistFileType
  !insertmacro ForEachFileType RemoveFileTypeVerb
  !insertmacro ForEachFileType RegisterFileType
  !insertmacro RegisterProjectType
  !insertmacro RegisterUrlScheme
  ; App Paths lets Explorer's address bar and the Run dialog resolve alula to alula.exe.
  ; Omit the Path value to preserve the launched process's PATH.
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\App Paths\alula.exe" "" "$INSTDIR\alula.exe"
  ; The optional sections below record the choices again when they are selected.
  !insertmacro UnregisterContextMenu
  WriteRegDWORD HKCU "Software\Alula" "ContextMenu" 0
  WriteRegDWORD HKCU "Software\Alula" "FileTypes" 0
  !insertmacro NotifyAssociationsChanged
SectionEnd

; Off by default in a new installation.
Section /o "$(ContextMenuSection)" SEC_CONTEXT_MENU
  !insertmacro RegisterContextMenu
  WriteRegDWORD HKCU "Software\Alula" "ContextMenu" 1
  !insertmacro NotifyAssociationsChanged
SectionEnd

; On by default in a new installation. A handler listed under a type makes Windows ask once which
; program to use.
Section "$(FileTypesSection)" SEC_FILE_TYPES
  !insertmacro ForEachFileType ListFileType
  WriteRegDWORD HKCU "Software\Alula" "FileTypes" 1
  !insertmacro NotifyAssociationsChanged
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_CONTEXT_MENU} "$(ContextMenuText)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_FILE_TYPES} "$(FileTypesText)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; The earlier choices are kept: updates run silently and show no page. /FILETYPES=1 or /FILETYPES=0
; and /CONTEXTMENU=1 or /CONTEXTMENU=0 on the command line, before /D, set them for a silent
; installation. An installation from before the choices were recorded keeps what it had: the context
; menu, which was always added, and no listing under the file types.
Function .onInit
  ReadRegStr $3 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula" "DisplayName"
  ${GetParameters} $1

  ReadRegDWORD $0 HKCU "Software\Alula" "ContextMenu"
  StrCmp $0 "" 0 context_menu_recorded
  StrCmp $3 "" context_menu_recorded
  StrCpy $0 "1"
  context_menu_recorded:
  ClearErrors
  ${GetOptions} $1 "/CONTEXTMENU=" $2
  IfErrors context_menu_decided
  StrCpy $0 $2
  context_menu_decided:
  StrCmp $0 "1" 0 context_menu_done
  !insertmacro SelectSection ${SEC_CONTEXT_MENU}
  context_menu_done:

  ReadRegDWORD $0 HKCU "Software\Alula" "FileTypes"
  StrCmp $0 "" 0 file_types_recorded
  StrCmp $3 "" file_types_recorded
  StrCpy $0 "0"
  file_types_recorded:
  ClearErrors
  ${GetOptions} $1 "/FILETYPES=" $2
  IfErrors file_types_decided
  StrCpy $0 $2
  file_types_decided:
  StrCmp $0 "0" 0 file_types_done
  !insertmacro UnselectSection ${SEC_FILE_TYPES}
  file_types_done:
FunctionEnd

Section "Uninstall"
  Call un.WaitForWinc
  SetShellVarContext current
  Delete "$SMPROGRAMS\Alula.lnk"
  Delete "$INSTDIR\alula.exe"
  Delete "$INSTDIR\winc-pty.exe"
  !insertmacro DeleteRetrying "OpenConsole.exe"
  !insertmacro DeleteRetrying "conpty.dll"
  !insertmacro DeleteRetrying "winc-watch"
  Delete "$INSTDIR\winc.ico"
  Delete "$INSTDIR\winc-installation"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\uninstall.exe"
  !insertmacro UpdateUserPath "Remove"
  Delete "$INSTDIR\bin\alula"
  Delete "$INSTDIR\bin\alula.cmd"
  RMDir "$INSTDIR\bin"
  Delete "$INSTDIR\icons\*.ico"
  RMDir "$INSTDIR\icons"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Alula"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\alula"
  !insertmacro ForEachFileType UnregisterFileType
  !insertmacro UnregisterProjectType
  !insertmacro ForEachRetiredFileType UnregisterFileType
  !insertmacro UnregisterContextMenu
  DeleteRegKey HKCU "Software\Classes\Applications\alula.exe"
  DeleteRegKey HKCU "Software\Classes\alula"
  DeleteRegKey HKCU "Software\Classes\alula.file"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Alula"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\App Paths\alula.exe"
  !insertmacro NotifyAssociationsChanged
SectionEnd
