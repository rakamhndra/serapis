# Sets PKEY_AppUserModel_ID on a Start Menu shortcut for per-user NSIS installs (ADR-0026).
# Windows has no built-in shortcut AUMID switch, so the installer invokes this script.
param(
    [Parameter(Mandatory = $true)][string]$Shortcut,
    [Parameter(Mandatory = $true)][string]$AppUserModelId
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Shortcut -PathType Leaf)) {
    throw "shortcut not found: $Shortcut"
}

$source = @'
using System;
using System.Runtime.InteropServices;

public static class ShortcutAumid {
    [ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
        void SetValue(ref PropertyKey key, ref PropVariant value);
        void Commit();
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PropertyKey {
        public Guid fmtid;
        public uint pid;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PropVariant {
        public ushort vt;
        public ushort reserved1;
        public ushort reserved2;
        public ushort reserved3;
        public IntPtr pointer;
        // Native PROPVARIANT is 16 B on x86 and 24 B on x64; this pads the union tail.
        public IntPtr padding;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHGetPropertyStoreFromParsingName(
        string path,
        IntPtr bindingContext,
        uint flags,
        ref Guid riid,
        [MarshalAs(UnmanagedType.Interface)] out IPropertyStore store);

    public static void Set(string path, string appId) {
        var key = new PropertyKey {
            fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"),
            pid = 5
        };
        var iid = new Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99");
        IPropertyStore store;
        SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 2, ref iid, out store);
        IntPtr value = Marshal.StringToCoTaskMemUni(appId);
        try {
            var variant = new PropVariant { vt = 31, pointer = value };
            store.SetValue(ref key, ref variant);
            store.Commit();
        } finally {
            Marshal.FreeCoTaskMem(value);
            Marshal.ReleaseComObject(store);
        }
    }
}
'@

Add-Type -TypeDefinition $source -Language CSharp
[ShortcutAumid]::Set($Shortcut, $AppUserModelId)
