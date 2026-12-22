#requires -Version 5.1
# Gives the staged program its icon, name and version. CEF supports changing the
# resources of its bootstrap program. The code of the program stays the same.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if ((Get-Content -Raw "$root/Cargo.toml") -notmatch '(?m)^version = "(\d+)\.(\d+)\.(\d+)"') { throw 'No version in Cargo.toml.' }
$version = [uint16[]]($Matches[1], $Matches[2], $Matches[3], 0)

if (!('CoeurResources' -as [type])) {
    Add-Type @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class CoeurResources {
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResource(string file, bool erase);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, int size);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr update, bool discard);

    const int Icon = 3, Group = 14, Version = 16;
    // Names and language used by the CEF program.
    const int MainIcon = 32512;
    const ushort English = 1033;

    static void Put(IntPtr update, int type, int name, byte[] data) {
        if (!UpdateResource(update, (IntPtr)type, (IntPtr)name, English, data, data.Length))
            throw new Win32Exception();
    }

    public static void Apply(string exe, string icon, ushort[] version, string[] strings) {
        IntPtr update = BeginUpdateResource(exe, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool done = false;
        try {
            byte[] file = File.ReadAllBytes(icon);
            int count = BitConverter.ToUInt16(file, 4);
            var group = new MemoryStream();
            group.Write(file, 0, 6);
            for (int i = 0; i < count; i++) {
                int entry = 6 + 16 * i;
                byte[] image = new byte[BitConverter.ToInt32(file, entry + 8)];
                Array.Copy(file, BitConverter.ToInt32(file, entry + 12), image, 0, image.Length);
                Put(update, Icon, i + 1, image);
                // A group names each image by number instead of by offset.
                group.Write(file, entry, 12);
                group.Write(BitConverter.GetBytes((ushort)(i + 1)), 0, 2);
            }
            Put(update, Group, MainIcon, group.ToArray());
            Put(update, Version, 1, VersionInfo(version, strings));
            done = true;
        } finally {
            if (!EndUpdateResource(update, !done) && done) throw new Win32Exception();
        }
    }

    // A block holds its sizes, a name, a value and other blocks, each one
    // aligned on four bytes.
    static byte[] Block(string name, byte[] value, int valueLength, bool text, params byte[][] children) {
        var data = new MemoryStream();
        Action align = () => { while (data.Length % 4 != 0) data.WriteByte(0); };
        data.Write(new byte[6], 0, 6);
        byte[] key = Encoding.Unicode.GetBytes(name + "\0");
        data.Write(key, 0, key.Length);
        align();
        data.Write(value, 0, value.Length);
        foreach (byte[] child in children) { align(); data.Write(child, 0, child.Length); }
        byte[] block = data.ToArray();
        BitConverter.GetBytes((ushort)block.Length).CopyTo(block, 0);
        BitConverter.GetBytes((ushort)valueLength).CopyTo(block, 2);
        BitConverter.GetBytes((ushort)(text ? 1 : 0)).CopyTo(block, 4);
        return block;
    }

    static byte[] VersionInfo(ushort[] v, string[] strings) {
        uint high = (uint)(v[0] << 16 | v[1]), low = (uint)(v[2] << 16 | v[3]);
        // Signature, structure version, file and product versions, flags mask,
        // flags, Windows, application, then unused fields.
        uint[] numbers = { 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0 };
        byte[] value = new byte[52];
        Buffer.BlockCopy(numbers, 0, value, 0, 52);
        var entries = new List<byte[]>();
        for (int i = 0; i < strings.Length; i += 2) {
            string text = strings[i + 1] + "\0";
            entries.Add(Block(strings[i], Encoding.Unicode.GetBytes(text), text.Length, true));
        }
        byte[] none = new byte[0];
        byte[] table = Block("040904B0", none, 0, true, entries.ToArray());
        byte[] translation = Block("Translation", new byte[] { 0x09, 0x04, 0xB0, 0x04 }, 4, false);
        return Block("VS_VERSION_INFO", value, 52, false,
            Block("StringFileInfo", none, 0, true, table),
            Block("VarFileInfo", none, 0, true, translation));
    }
}
'@
}

$name = 'Coeur Browser'
$number = $version[0..2] -join '.'
$file = (Resolve-Path -LiteralPath $Exe).Path
$strings = @(
    'CompanyName', $name
    'FileDescription', $name
    'FileVersion', $number
    'InternalName', 'coeur_browser'
    'LegalCopyright', 'Copyright (C) 2026 Coeur Browser. Contains the Chromium Embedded Framework.'
    'OriginalFilename', 'coeur_browser.exe'
    'ProductName', $name
    'ProductVersion', $number
)
# An antivirus can hold a program that was just copied.
for ($try = 1; ; $try++) {
    try { [CoeurResources]::Apply($file, "$root/assets/brand/coeur.ico", $version, $strings); break }
    catch { if ($try -eq 10) { throw }; Start-Sleep -Milliseconds 300 }
}
