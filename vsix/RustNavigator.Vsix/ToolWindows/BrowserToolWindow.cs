using System;
using System.Runtime.InteropServices;
using Microsoft.VisualStudio.Imaging.Interop;
using Microsoft.VisualStudio.Shell;
using Microsoft.VisualStudio.Shell.Interop;

namespace RustNavigator.Vsix.ToolWindows
{
    [Guid(PackageGuids.ToolWindowGuidString)]
    public class BrowserToolWindow : ToolWindowPane
    {
        private readonly BrowserHostControl _panel;

        public BrowserToolWindow() : base(null)
        {
            Caption = "RustNavigator";
            BitmapImageMoniker = new ImageMoniker
            {
                Guid = PackageGuids.ImageManifest,
                Id = PackageGuids.IconBrowser,
            };
            _panel = new BrowserHostControl();
            _panel.TitleChanged += OnBrowserTitleChanged;
            _panel.ActivateFrameRequested += OnActivateFrameRequested;
            Content = _panel;
        }

        private void OnBrowserTitleChanged(string pageTitle)
        {
            var trimmed = (pageTitle ?? "").Trim();
            Caption = string.IsNullOrEmpty(trimmed) || string.Equals(trimmed, "RustNavigator", StringComparison.OrdinalIgnoreCase)
                ? "RustNavigator"
                : "RustNavigator  -  " + trimmed;
        }

        private void OnActivateFrameRequested()
        {
            ThreadHelper.ThrowIfNotOnUIThread();
            if (Frame is IVsWindowFrame f)
            {
                try { f.Show(); } catch { }
            }
        }
    }
}
