using System;

namespace RustNavigator.Vsix
{
    internal static class PackageGuids
    {
        public const string PackageGuidString = "aab9c52d-cf4b-4b02-8a7f-2a45f3a9a181";
        public const string CmdSetGuidString = "d536e6d1-f9de-47a4-b90e-1dc20519cbe3";
        public const string ToolWindowGuidString = "4c99b639-0f64-4786-8f5e-ca037cc6c384";

        public static readonly Guid CmdSet = new Guid(CmdSetGuidString);

        public const int CmdIdShowBrowser = 0x0100;

        // Custom image moniker (must match rustnavigator.imagemanifest).
        public const string ImageManifestGuidString = "a59ddf35-aab6-4784-997b-c2374149915e";
        public static readonly Guid ImageManifest = new Guid(ImageManifestGuidString);
        public const int IconBrowser = 1;
    }
}
