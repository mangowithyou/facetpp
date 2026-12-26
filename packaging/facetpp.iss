#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef ArchTag
  #define ArchTag "x86_64"
#endif
#ifndef StageDir
  #define StageDir "dist\facetpp"
#endif
#ifndef OutBase
  #define OutBase "facetpp-setup-windows-x86_64"
#endif

[Setup]
AppId={{9C4D1E72-8A15-4F3B-B621-4E9C2A7D5510}
AppName=Facet++
AppVersion={#AppVersion}
AppPublisher=mangowithyou
AppPublisherURL=https://github.com/mangowithyou/facetpp
AppSupportURL=https://github.com/mangowithyou/facetpp/issues
DefaultDirName={localappdata}\Programs\Facet++
DefaultGroupName=Facet++
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ChangesEnvironment=yes
OutputDir=.
OutputBaseFilename={#OutBase}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
#if ArchTag == "x86_64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#elif ArchTag == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#endif

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}\bin"; Check: NeedsAddPath('{app}\bin')

[Icons]
Name: "{group}\Facet++ Setup (Wire AI Apps)"; Filename: "{cmd}"; Parameters: "/k python ""{app}\setup.py"" --skip-build"
Name: "{group}\Uninstall Facet++"; Filename: "{uninstallexe}"

[Code]
function NeedsAddPath(Param: string): boolean;
var
  OrigPath, NormParam: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  NormParam := Uppercase(RemoveBackslashUnlessRoot(Param));
  Result := (Pos(';' + NormParam + ';', ';' + Uppercase(OrigPath) + ';') = 0) and
            (Pos(';' + NormParam + '\;', ';' + Uppercase(OrigPath) + ';') = 0);
end;
