# Software-OpenGL (llvmpipe) systemweit einrichten: Die Runner haben keine Grafikkarte.
$ErrorActionPreference='Stop'
New-Item -ItemType Directory C:\mesa -Force | Out-Null
gh release download --repo pal1000/mesa-dist-win --pattern '*release-msvc.7z' --dir C:\mesa
7z x (Get-ChildItem C:\mesa\*.7z)[0].FullName -oC:\mesa\x -y | Select-Object -Last 3
Get-ChildItem C:\mesa\x\x64 | Select-Object Name,Length | Format-Table | Out-String | Write-Host
Copy-Item C:\mesa\x\x64\*.dll C:\Windows\System32\ -Exclude opengl32.dll -Force -ErrorAction Continue
Copy-Item C:\mesa\x\x64\libgallium_wgl.dll C:\Windows\System32\mesadrv.dll -Force
$k='HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\OpenGLDrivers\MSOGL'
New-Item $k -Force | Out-Null
New-ItemProperty $k DLL -Value 'mesadrv.dll' -PropertyType String -Force | Out-Null
foreach($p in @{DriverVersion=1;Flags=1;Version=2}.GetEnumerator()){ New-ItemProperty $k $p.Key -Value $p.Value -PropertyType DWord -Force | Out-Null }
