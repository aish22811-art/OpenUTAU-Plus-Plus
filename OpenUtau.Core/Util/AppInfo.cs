namespace OpenUtau.Core.Util {
    /// <summary>
    /// Branding and update-source settings for OpenUTAU++.
    /// Set <see cref="GithubRepo"/> to "your-github-username/your-repo-name": the updater,
    /// the Help menu and the Report Issue link all read it from here.
    /// </summary>
    public static class AppInfo {
        public const string Name = "OpenUTAU++";
        public const string GithubRepo = "aish22811-art/OpenUTAU-Plus-Plus";
        public static string RepoUrl => $"https://github.com/{GithubRepo}";
        public static string ReleasesApiUrl => $"https://api.github.com/repos/{GithubRepo}/releases?per_page=100";
    }
}
