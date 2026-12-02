Woop for Windows

To install it for your user, with no administrator, open PowerShell in this
folder and run:

    powershell -ExecutionPolicy Bypass -File install.ps1

Woop is then in the Start menu. Run it again, with Woop closed, to update.
To remove it, use the list of installed programs of Windows.

This version is not signed: the first time it opens, Windows may say that it
protected your computer. Choose "More info" and then "Run anyway" if the
checksum of the zip matches the one published with it:

    Get-FileHash woop-*-windows-x86_64.zip -Algorithm SHA256
