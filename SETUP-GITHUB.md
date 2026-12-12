# OpenUTAU++ : GitHub + updater setup

## 1. Copy these files over your project (same folders)
Everything in this zip mirrors your project's folder layout. Extract it over
`H:\OpenUTAU++\OpenUtau-master\OpenUtau-master`, replacing when asked.

## 2. Set your repo name (one place)
Open `OpenUtau.Core\Util\AppInfo.cs` and change
    GithubRepo = "YOUR_GITHUB_USERNAME/OpenUTAU-PlusPlus"
to your real "username/repo". The updater, Help menu and issue link all read it.

## 3. Remove workflows you don't need
In `.github\workflows` delete: pr-test.yml, release-cleanup.yml, stale.yml, worldline-build.yml
(they belong to upstream OpenUtau and will only produce failing runs in your repo).
Keep build.yml (the one from this zip).

## 4. Create the repo (must be PUBLIC, or the updater cannot read it)
On github.com: New repository -> name e.g. OpenUTAU-PlusPlus -> Public ->
do NOT tick "Add README/.gitignore/license" (your project already has them).
Then, in PowerShell in your project folder:

    git init
    git add .
    git status          # check: no bin/, obj/, prefs.json, no VOCALOID6 files
    git commit -m "OpenUTAU++ initial commit"
    git branch -M main
    git remote add origin https://github.com/USERNAME/OpenUTAU-PlusPlus.git
    git push -u origin main

## 5. Make your first release
GitHub repo -> Actions -> "Release OpenUTAU++" -> Run workflow ->
channel: stable, version: 1.0.0 (any X.Y.Z), draft: off.
Wait for the green check. A release appears with
OpenUTAU-PlusPlus-win-x64.zip and appcast.win-x64.xml.

## 6. How updating then works
Rebuild the app with the new AppInfo.cs. Dev builds from Visual Studio / dotnet build have
version 0.0.0, so they always see the latest release as "update available".
Release builds stamped by the workflow (e.g. 1.0.0) update when you publish a higher version
(e.g. run the workflow again with 1.0.1).
