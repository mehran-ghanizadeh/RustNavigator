using System;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.VisualStudio.Shell;
using RustNavigator.Vsix.ToolWindows;
using Task = System.Threading.Tasks.Task;

namespace RustNavigator.Vsix
{
    [PackageRegistration(UseManagedResourcesOnly = true, AllowsBackgroundLoading = true)]
    [InstalledProductRegistration("RustNavigator", "RustNavigator (Rust + GPUI + WebView2) as a dockable VS tool window.", "0.1.0")]
    [ProvideMenuResource("Menus.ctmenu", 1)]
    [ProvideToolWindow(typeof(BrowserToolWindow))]
    [Guid(PackageGuids.PackageGuidString)]
    public sealed class RustNavigatorPackage : AsyncPackage
    {
        protected override async Task InitializeAsync(CancellationToken cancellationToken, IProgress<ServiceProgressData> progress)
        {
            await base.InitializeAsync(cancellationToken, progress);
            await Commands.ShowBrowserCommand.InitializeAsync(this);
        }
    }
}
