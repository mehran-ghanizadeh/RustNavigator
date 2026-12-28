using System;
using System.ComponentModel.Design;
using Microsoft.VisualStudio.Shell;
using RustNavigator.Vsix.ToolWindows;
using Task = System.Threading.Tasks.Task;

namespace RustNavigator.Vsix.Commands
{
    internal sealed class ShowBrowserCommand
    {
        private readonly AsyncPackage _package;

        private ShowBrowserCommand(AsyncPackage package, OleMenuCommandService commandService)
        {
            _package = package;
            var cmdId = new CommandID(PackageGuids.CmdSet, PackageGuids.CmdIdShowBrowser);
            commandService.AddCommand(new MenuCommand(Execute, cmdId));
        }

        public static async Task InitializeAsync(AsyncPackage package)
        {
            await ThreadHelper.JoinableTaskFactory.SwitchToMainThreadAsync(package.DisposalToken);
            var commandService = (OleMenuCommandService)await package.GetServiceAsync(typeof(IMenuCommandService));
            if (commandService != null)
            {
                _ = new ShowBrowserCommand(package, commandService);
            }
        }

        private void Execute(object sender, EventArgs e)
        {
            _package.JoinableTaskFactory.RunAsync(async () =>
            {
                var window = await _package.ShowToolWindowAsync(
                    typeof(BrowserToolWindow), 0, true, _package.DisposalToken);
                if (window?.Frame == null)
                    throw new NotSupportedException("Cannot create RustNavigator tool window.");
            }).FileAndForget("RustNavigator.Vsix/ShowBrowser");
        }
    }
}
