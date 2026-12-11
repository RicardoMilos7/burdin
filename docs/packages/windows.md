# `windows`

Version: `0.1.0`

```burdin
use windows
```

## Surface

| Item | Signature |
| --- | --- |
| `com.COINIT_MULTITHREADED` | `const COINIT_MULTITHREADED: u32 = 0` |
| `com.COINIT_APARTMENTTHREADED` | `const COINIT_APARTMENTTHREADED: u32 = 2` |
| `com.COINIT_DISABLE_OLE1DDE` | `const COINIT_DISABLE_OLE1DDE: u32 = 4` |
| `com.COINIT_SPEED_OVER_MEMORY` | `const COINIT_SPEED_OVER_MEMORY: u32 = 8` |
| `com.CLSCTX_INPROC_SERVER` | `const CLSCTX_INPROC_SERVER: u32 = 1` |
| `com.CLSCTX_INPROC_HANDLER` | `const CLSCTX_INPROC_HANDLER: u32 = 2` |
| `com.CLSCTX_LOCAL_SERVER` | `const CLSCTX_LOCAL_SERVER: u32 = 4` |
| `com.CLSCTX_REMOTE_SERVER` | `const CLSCTX_REMOTE_SERVER: u32 = 16` |
| `com.CLSCTX_ALL` | `const CLSCTX_ALL: u32 = 23` |
| `com.GUID` | `struct GUID : Copy repr(C)` |
| `com.IID` | `type IID = GUID` |
| `com.CLSID` | `type CLSID = GUID` |
| `com.CoInitializeEx` | `extern "C" fn CoInitializeEx(pvReserved: CPtr<CVoid>, dwCoInit: u32): i32` |
| `com.CoUninitialize` | `extern "C" fn CoUninitialize()` |
| `com.CoCreateInstance` | `extern "C" fn CoCreateInstance( rclsid: CPtr<CLSID>, pUnkOuter: CPtr<CVoid>, dwClsContext: u32, riid: CPtr<IID>, ppv: CPtr<CPtr<CVoid>>, ): i32` |
| `com.CoTaskMemAlloc` | `extern "C" fn CoTaskMemAlloc(cb: usize): CPtr<CVoid>` |
| `com.CoTaskMemFree` | `extern "C" fn CoTaskMemFree(pv: CPtr<CVoid>)` |
| `com.CLSIDFromString` | `extern "C" fn CLSIDFromString(lpsz: CPtr<u16>, pclsid: CPtr<CLSID>): i32` |
| `com.StringFromGUID2` | `extern "C" fn StringFromGUID2(rguid: CPtr<GUID>, lpsz: CPtr<u16>, cchMax: i32): i32` |
| `console.STD_INPUT_HANDLE` | `const STD_INPUT_HANDLE: u32 = 4294967286` |
| `console.STD_OUTPUT_HANDLE` | `const STD_OUTPUT_HANDLE: u32 = 4294967285` |
| `console.STD_ERROR_HANDLE` | `const STD_ERROR_HANDLE: u32 = 4294967284` |
| `console.ENABLE_PROCESSED_INPUT` | `const ENABLE_PROCESSED_INPUT: u32 = 1` |
| `console.ENABLE_LINE_INPUT` | `const ENABLE_LINE_INPUT: u32 = 2` |
| `console.ENABLE_ECHO_INPUT` | `const ENABLE_ECHO_INPUT: u32 = 4` |
| `console.ENABLE_WINDOW_INPUT` | `const ENABLE_WINDOW_INPUT: u32 = 8` |
| `console.ENABLE_MOUSE_INPUT` | `const ENABLE_MOUSE_INPUT: u32 = 16` |
| `console.ENABLE_VIRTUAL_TERMINAL_INPUT` | `const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 512` |
| `console.ENABLE_PROCESSED_OUTPUT` | `const ENABLE_PROCESSED_OUTPUT: u32 = 1` |
| `console.ENABLE_WRAP_AT_EOL_OUTPUT` | `const ENABLE_WRAP_AT_EOL_OUTPUT: u32 = 2` |
| `console.ENABLE_VIRTUAL_TERMINAL_PROCESSING` | `const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 4` |
| `console.DISABLE_NEWLINE_AUTO_RETURN` | `const DISABLE_NEWLINE_AUTO_RETURN: u32 = 8` |
| `console.FOREGROUND_BLUE` | `const FOREGROUND_BLUE: u32 = 1` |
| `console.FOREGROUND_GREEN` | `const FOREGROUND_GREEN: u32 = 2` |
| `console.FOREGROUND_RED` | `const FOREGROUND_RED: u32 = 4` |
| `console.FOREGROUND_INTENSITY` | `const FOREGROUND_INTENSITY: u32 = 8` |
| `console.BACKGROUND_BLUE` | `const BACKGROUND_BLUE: u32 = 16` |
| `console.BACKGROUND_GREEN` | `const BACKGROUND_GREEN: u32 = 32` |
| `console.BACKGROUND_RED` | `const BACKGROUND_RED: u32 = 64` |
| `console.BACKGROUND_INTENSITY` | `const BACKGROUND_INTENSITY: u32 = 128` |
| `console.CP_UTF8` | `const CP_UTF8: u32 = 65001` |
| `console.COORD` | `struct COORD : Copy repr(C)` |
| `console.SMALL_RECT` | `struct SMALL_RECT : Copy repr(C)` |
| `console.CONSOLE_SCREEN_BUFFER_INFO` | `struct CONSOLE_SCREEN_BUFFER_INFO : Copy repr(C)` |
| `console.GetStdHandle` | `extern "C" fn GetStdHandle(nStdHandle: u32): i64` |
| `console.GetConsoleMode` | `extern "C" fn GetConsoleMode(hConsoleHandle: i64, lpMode: CPtr<u32>): i32` |
| `console.SetConsoleMode` | `extern "C" fn SetConsoleMode(hConsoleHandle: i64, dwMode: u32): i32` |
| `console.ReadConsoleW` | `extern "C" fn ReadConsoleW( hConsoleInput: i64, lpBuffer: CPtr<CVoid>, nNumberOfCharsToRead: u32, lpNumberOfCharsRead: CPtr<u32>, pInputControl: CPtr<CVoid>, ): i32` |
| `console.WriteConsoleW` | `extern "C" fn WriteConsoleW( hConsoleOutput: i64, lpBuffer: CPtr<CVoid>, nNumberOfCharsToWrite: u32, lpNumberOfCharsWritten: CPtr<u32>, lpReserved: CPtr<CVoid>, ): i32` |
| `console.GetConsoleScreenBufferInfo` | `extern "C" fn GetConsoleScreenBufferInfo(hConsoleOutput: i64, lpConsoleScreenBufferInfo: CPtr<CONSOLE_SCREEN_BUFFER_INFO>): i32` |
| `console.SetConsoleTextAttribute` | `extern "C" fn SetConsoleTextAttribute(hConsoleOutput: i64, wAttributes: u16): i32` |
| `console.SetConsoleTitleW` | `extern "C" fn SetConsoleTitleW(lpConsoleTitle: CPtr<u16>): i32` |
| `console.GetConsoleCP` | `extern "C" fn GetConsoleCP(): u32` |
| `console.GetConsoleOutputCP` | `extern "C" fn GetConsoleOutputCP(): u32` |
| `console.SetConsoleCP` | `extern "C" fn SetConsoleCP(wCodePageID: u32): i32` |
| `console.SetConsoleOutputCP` | `extern "C" fn SetConsoleOutputCP(wCodePageID: u32): i32` |
| `fs.FILE_LIST_DIRECTORY` | `const FILE_LIST_DIRECTORY: u32 = 1` |
| `fs.GENERIC_READ` | `const GENERIC_READ: u32 = 2147483648` |
| `fs.GENERIC_WRITE` | `const GENERIC_WRITE: u32 = 1073741824` |
| `fs.GENERIC_EXECUTE` | `const GENERIC_EXECUTE: u32 = 536870912` |
| `fs.GENERIC_ALL` | `const GENERIC_ALL: u32 = 268435456` |
| `fs.FILE_SHARE_READ` | `const FILE_SHARE_READ: u32 = 1` |
| `fs.FILE_SHARE_WRITE` | `const FILE_SHARE_WRITE: u32 = 2` |
| `fs.FILE_SHARE_DELETE` | `const FILE_SHARE_DELETE: u32 = 4` |
| `fs.FILE_SHARE_ALL` | `const FILE_SHARE_ALL: u32 = 7` |
| `fs.CREATE_NEW` | `const CREATE_NEW: u32 = 1` |
| `fs.CREATE_ALWAYS` | `const CREATE_ALWAYS: u32 = 2` |
| `fs.OPEN_EXISTING` | `const OPEN_EXISTING: u32 = 3` |
| `fs.OPEN_ALWAYS` | `const OPEN_ALWAYS: u32 = 4` |
| `fs.TRUNCATE_EXISTING` | `const TRUNCATE_EXISTING: u32 = 5` |
| `fs.FILE_ATTRIBUTE_READONLY` | `const FILE_ATTRIBUTE_READONLY: u32 = 1` |
| `fs.FILE_ATTRIBUTE_HIDDEN` | `const FILE_ATTRIBUTE_HIDDEN: u32 = 2` |
| `fs.FILE_ATTRIBUTE_DIRECTORY` | `const FILE_ATTRIBUTE_DIRECTORY: u32 = 16` |
| `fs.FILE_ATTRIBUTE_NORMAL` | `const FILE_ATTRIBUTE_NORMAL: u32 = 128` |
| `fs.FILE_ATTRIBUTE_REPARSE_POINT` | `const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 1024` |
| `fs.FILE_FLAG_BACKUP_SEMANTICS` | `const FILE_FLAG_BACKUP_SEMANTICS: u32 = 33554432` |
| `fs.FILE_FLAG_OVERLAPPED` | `const FILE_FLAG_OVERLAPPED: u32 = 1073741824` |
| `fs.INVALID_FILE_ATTRIBUTES` | `const INVALID_FILE_ATTRIBUTES: u32 = 4294967295` |
| `fs.FILE_NOTIFY_CHANGE_FILE_NAME` | `const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 1` |
| `fs.FILE_NOTIFY_CHANGE_DIR_NAME` | `const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 2` |
| `fs.FILE_NOTIFY_CHANGE_ATTRIBUTES` | `const FILE_NOTIFY_CHANGE_ATTRIBUTES: u32 = 4` |
| `fs.FILE_NOTIFY_CHANGE_SIZE` | `const FILE_NOTIFY_CHANGE_SIZE: u32 = 8` |
| `fs.FILE_NOTIFY_CHANGE_LAST_WRITE` | `const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 16` |
| `fs.FILE_NOTIFY_CHANGE_CREATION` | `const FILE_NOTIFY_CHANGE_CREATION: u32 = 64` |
| `fs.FILE_ACTION_ADDED` | `const FILE_ACTION_ADDED: u32 = 1` |
| `fs.FILE_ACTION_REMOVED` | `const FILE_ACTION_REMOVED: u32 = 2` |
| `fs.FILE_ACTION_MODIFIED` | `const FILE_ACTION_MODIFIED: u32 = 3` |
| `fs.FILE_ACTION_RENAMED_OLD_NAME` | `const FILE_ACTION_RENAMED_OLD_NAME: u32 = 4` |
| `fs.FILE_ACTION_RENAMED_NEW_NAME` | `const FILE_ACTION_RENAMED_NEW_NAME: u32 = 5` |
| `fs.WAIT_OBJECT_0` | `const WAIT_OBJECT_0: u32 = 0` |
| `fs.WAIT_TIMEOUT` | `const WAIT_TIMEOUT: u32 = 258` |
| `fs.WAIT_FAILED` | `const WAIT_FAILED: u32 = 4294967295` |
| `fs.INFINITE` | `const INFINITE: u32 = 4294967295` |
| `fs.MOVEFILE_REPLACE_EXISTING` | `const MOVEFILE_REPLACE_EXISTING: u32 = 1` |
| `fs.MOVEFILE_COPY_ALLOWED` | `const MOVEFILE_COPY_ALLOWED: u32 = 2` |
| `fs.FILETIME` | `struct FILETIME : Copy repr(C)` |
| `fs.SECURITY_ATTRIBUTES` | `struct SECURITY_ATTRIBUTES : Copy repr(C)` |
| `fs.OVERLAPPED` | `struct OVERLAPPED : Copy repr(C)` |
| `fs.FILE_NOTIFY_INFORMATION` | `struct FILE_NOTIFY_INFORMATION : Copy repr(C)` |
| `fs.WIN32_FIND_DATAW` | `struct WIN32_FIND_DATAW : Copy repr(C)` |
| `fs.CreateFileW` | `extern "C" fn CreateFileW( lpFileName: CPtr<u16>, dwDesiredAccess: u32, dwShareMode: u32, lpSecurityAttributes: CPtr<SECURITY_ATTRIBUTES>, dwCreationDisposition: u32, dwFlagsAndAttributes: u32, hTemplateFile: i64, ): i64` |
| `fs.ReadFile` | `extern "C" fn ReadFile( hFile: i64, lpBuffer: CPtr<CVoid>, nNumberOfBytesToRead: u32, lpNumberOfBytesRead: CPtr<u32>, lpOverlapped: CPtr<OVERLAPPED>, ): i32` |
| `fs.WriteFile` | `extern "C" fn WriteFile( hFile: i64, lpBuffer: CPtr<CVoid>, nNumberOfBytesToWrite: u32, lpNumberOfBytesWritten: CPtr<u32>, lpOverlapped: CPtr<OVERLAPPED>, ): i32` |
| `fs.DeleteFileW` | `extern "C" fn DeleteFileW(lpFileName: CPtr<u16>): i32` |
| `fs.MoveFileExW` | `extern "C" fn MoveFileExW(lpExistingFileName: CPtr<u16>, lpNewFileName: CPtr<u16>, dwFlags: u32): i32` |
| `fs.CreateDirectoryW` | `extern "C" fn CreateDirectoryW(lpPathName: CPtr<u16>, lpSecurityAttributes: CPtr<SECURITY_ATTRIBUTES>): i32` |
| `fs.RemoveDirectoryW` | `extern "C" fn RemoveDirectoryW(lpPathName: CPtr<u16>): i32` |
| `fs.GetFileAttributesW` | `extern "C" fn GetFileAttributesW(lpFileName: CPtr<u16>): u32` |
| `fs.FindFirstFileW` | `extern "C" fn FindFirstFileW(lpFileName: CPtr<u16>, lpFindFileData: CPtr<WIN32_FIND_DATAW>): i64` |
| `fs.FindNextFileW` | `extern "C" fn FindNextFileW(hFindFile: i64, lpFindFileData: CPtr<WIN32_FIND_DATAW>): i32` |
| `fs.FindClose` | `extern "C" fn FindClose(hFindFile: i64): i32` |
| `fs.FlushFileBuffers` | `extern "C" fn FlushFileBuffers(hFile: i64): i32` |
| `fs.GetFileSizeEx` | `extern "C" fn GetFileSizeEx(hFile: i64, lpFileSize: CPtr<i64>): i32` |
| `fs.ReadDirectoryChangesW` | `extern "C" fn ReadDirectoryChangesW( hDirectory: i64, lpBuffer: CPtr<CVoid>, nBufferLength: u32, bWatchSubtree: i32, dwNotifyFilter: u32, lpBytesReturned: CPtr<u32>, lpOverlapped: CPtr<OVERLAPPED>, lpCompletionRoutine: CPtr<CVoid>, ): i32` |
| `fs.CreateEventW` | `extern "C" fn CreateEventW( lpEventAttributes: CPtr<SECURITY_ATTRIBUTES>, bManualReset: i32, bInitialState: i32, lpName: CPtr<u16>, ): i64` |
| `fs.SetEvent` | `extern "C" fn SetEvent(hEvent: i64): i32` |
| `fs.ResetEvent` | `extern "C" fn ResetEvent(hEvent: i64): i32` |
| `fs.WaitForSingleObject` | `extern "C" fn WaitForSingleObject(hHandle: i64, dwMilliseconds: u32): u32` |
| `fs.WaitForMultipleObjects` | `extern "C" fn WaitForMultipleObjects(nCount: u32, lpHandles: CPtr<i64>, bWaitAll: i32, dwMilliseconds: u32): u32` |
| `fs.GetOverlappedResult` | `extern "C" fn GetOverlappedResult( hFile: i64, lpOverlapped: CPtr<OVERLAPPED>, lpNumberOfBytesTransferred: CPtr<u32>, bWait: i32, ): i32` |
| `fs.CancelIoEx` | `extern "C" fn CancelIoEx(hFile: i64, lpOverlapped: CPtr<OVERLAPPED>): i32` |
| `memory.MEM_COMMIT` | `const MEM_COMMIT: u32 = 4096` |
| `memory.MEM_RESERVE` | `const MEM_RESERVE: u32 = 8192` |
| `memory.MEM_DECOMMIT` | `const MEM_DECOMMIT: u32 = 16384` |
| `memory.MEM_RELEASE` | `const MEM_RELEASE: u32 = 32768` |
| `memory.PAGE_NOACCESS` | `const PAGE_NOACCESS: u32 = 1` |
| `memory.PAGE_READONLY` | `const PAGE_READONLY: u32 = 2` |
| `memory.PAGE_READWRITE` | `const PAGE_READWRITE: u32 = 4` |
| `memory.PAGE_EXECUTE_READ` | `const PAGE_EXECUTE_READ: u32 = 32` |
| `memory.PAGE_EXECUTE_READWRITE` | `const PAGE_EXECUTE_READWRITE: u32 = 64` |
| `memory.SYSTEM_INFO` | `struct SYSTEM_INFO : Copy repr(C)` |
| `memory.VirtualAlloc` | `extern "C" fn VirtualAlloc(lpAddress: CPtr<CVoid>, dwSize: usize, flAllocationType: u32, flProtect: u32): CPtr<CVoid>` |
| `memory.VirtualFree` | `extern "C" fn VirtualFree(lpAddress: CPtr<CVoid>, dwSize: usize, dwFreeType: u32): i32` |
| `memory.VirtualProtect` | `extern "C" fn VirtualProtect(lpAddress: CPtr<CVoid>, dwSize: usize, flNewProtect: u32, lpflOldProtect: CPtr<u32>): i32` |
| `memory.GetSystemInfo` | `extern "C" fn GetSystemInfo(lpSystemInfo: CPtr<SYSTEM_INFO>)` |
| `process.STILL_ACTIVE` | `const STILL_ACTIVE: u32 = 259` |
| `process.CREATE_NEW_PROCESS_GROUP` | `const CREATE_NEW_PROCESS_GROUP: u32 = 512` |
| `process.CREATE_NO_WINDOW` | `const CREATE_NO_WINDOW: u32 = 134217728` |
| `process.STARTF_USESTDHANDLES` | `const STARTF_USESTDHANDLES: u32 = 256` |
| `process.STARTUPINFOW` | `struct STARTUPINFOW : Copy repr(C)` |
| `process.PROCESS_INFORMATION` | `struct PROCESS_INFORMATION : Copy repr(C)` |
| `process.CreateProcessW` | `extern "C" fn CreateProcessW( lpApplicationName: CPtr<u16>, lpCommandLine: CPtr<u16>, lpProcessAttributes: CPtr<CVoid>, lpThreadAttributes: CPtr<CVoid>, bInheritHandles: i32, dwCreationFlags: u32, lpEnvironment: CPtr<CVoid>, lpCurrentDirectory: CPtr<u16>, lpStartupInfo: CPtr<STARTUPINFOW>, lpProcessInformation: CPtr<PROCESS_INFORMATION>, ): i32` |
| `process.ExitProcess` | `extern "C" fn ExitProcess(uExitCode: u32)` |
| `process.TerminateProcess` | `extern "C" fn TerminateProcess(hProcess: i64, uExitCode: u32): i32` |
| `process.GetExitCodeProcess` | `extern "C" fn GetExitCodeProcess(hProcess: i64, lpExitCode: CPtr<u32>): i32` |
| `process.GetCommandLineW` | `extern "C" fn GetCommandLineW(): CPtr<u16>` |
| `process.GetEnvironmentVariableW` | `extern "C" fn GetEnvironmentVariableW(lpName: CPtr<u16>, lpBuffer: CPtr<u16>, nSize: u32): u32` |
| `process.SetEnvironmentVariableW` | `extern "C" fn SetEnvironmentVariableW(lpName: CPtr<u16>, lpValue: CPtr<u16>): i32` |
| `process.GetModuleFileNameW` | `extern "C" fn GetModuleFileNameW(hModule: i64, lpFilename: CPtr<u16>, nSize: u32): u32` |
| `process.LoadLibraryW` | `extern "C" fn LoadLibraryW(lpLibFileName: CPtr<u16>): i64` |
| `process.GetProcAddress` | `extern "C" fn GetProcAddress(hModule: i64, lpProcName: CPtr<CChar>): CPtr<CVoid>` |
| `process.FreeLibrary` | `extern "C" fn FreeLibrary(hLibModule: i64): i32` |
| `registry.HKEY_CLASSES_ROOT` | `const HKEY_CLASSES_ROOT: u64 = 2147483648` |
| `registry.HKEY_CURRENT_USER` | `const HKEY_CURRENT_USER: u64 = 2147483649` |
| `registry.HKEY_LOCAL_MACHINE` | `const HKEY_LOCAL_MACHINE: u64 = 2147483650` |
| `registry.HKEY_USERS` | `const HKEY_USERS: u64 = 2147483651` |
| `registry.HKEY_CURRENT_CONFIG` | `const HKEY_CURRENT_CONFIG: u64 = 2147483653` |
| `registry.KEY_QUERY_VALUE` | `const KEY_QUERY_VALUE: u32 = 1` |
| `registry.KEY_SET_VALUE` | `const KEY_SET_VALUE: u32 = 2` |
| `registry.KEY_CREATE_SUB_KEY` | `const KEY_CREATE_SUB_KEY: u32 = 4` |
| `registry.KEY_ENUMERATE_SUB_KEYS` | `const KEY_ENUMERATE_SUB_KEYS: u32 = 8` |
| `registry.KEY_NOTIFY` | `const KEY_NOTIFY: u32 = 16` |
| `registry.KEY_READ` | `const KEY_READ: u32 = 131097` |
| `registry.KEY_WRITE` | `const KEY_WRITE: u32 = 131078` |
| `registry.KEY_ALL_ACCESS` | `const KEY_ALL_ACCESS: u32 = 983103` |
| `registry.REG_NONE` | `const REG_NONE: u32 = 0` |
| `registry.REG_SZ` | `const REG_SZ: u32 = 1` |
| `registry.REG_EXPAND_SZ` | `const REG_EXPAND_SZ: u32 = 2` |
| `registry.REG_BINARY` | `const REG_BINARY: u32 = 3` |
| `registry.REG_DWORD` | `const REG_DWORD: u32 = 4` |
| `registry.REG_MULTI_SZ` | `const REG_MULTI_SZ: u32 = 7` |
| `registry.REG_QWORD` | `const REG_QWORD: u32 = 11` |
| `registry.REG_OPTION_NON_VOLATILE` | `const REG_OPTION_NON_VOLATILE: u32 = 0` |
| `registry.REG_OPTION_VOLATILE` | `const REG_OPTION_VOLATILE: u32 = 1` |
| `registry.RegOpenKeyExW` | `extern "C" fn RegOpenKeyExW(hKey: u64, lpSubKey: CPtr<u16>, ulOptions: u32, samDesired: u32, phkResult: CPtr<u64>): i32` |
| `registry.RegCreateKeyExW` | `extern "C" fn RegCreateKeyExW( hKey: u64, lpSubKey: CPtr<u16>, Reserved: u32, lpClass: CPtr<u16>, dwOptions: u32, samDesired: u32, lpSecurityAttributes: CPtr<CVoid>, phkResult: CPtr<u64>, lpdwDisposition: CPtr<u32>, ): i32` |
| `registry.RegCloseKey` | `extern "C" fn RegCloseKey(hKey: u64): i32` |
| `registry.RegQueryValueExW` | `extern "C" fn RegQueryValueExW( hKey: u64, lpValueName: CPtr<u16>, lpReserved: CPtr<u32>, lpType: CPtr<u32>, lpData: CPtr<u8>, lpcbData: CPtr<u32>, ): i32` |
| `registry.RegSetValueExW` | `extern "C" fn RegSetValueExW(hKey: u64, lpValueName: CPtr<u16>, Reserved: u32, dwType: u32, lpData: CPtr<u8>, cbData: u32): i32` |
| `registry.RegDeleteValueW` | `extern "C" fn RegDeleteValueW(hKey: u64, lpValueName: CPtr<u16>): i32` |
| `registry.RegDeleteKeyW` | `extern "C" fn RegDeleteKeyW(hKey: u64, lpSubKey: CPtr<u16>): i32` |
| `registry.RegEnumKeyExW` | `extern "C" fn RegEnumKeyExW( hKey: u64, dwIndex: u32, lpName: CPtr<u16>, lpcchName: CPtr<u32>, lpReserved: CPtr<u32>, lpClass: CPtr<u16>, lpcchClass: CPtr<u32>, lpftLastWriteTime: CPtr<CVoid>, ): i32` |
| `registry.RegEnumValueW` | `extern "C" fn RegEnumValueW( hKey: u64, dwIndex: u32, lpValueName: CPtr<u16>, lpcchValueName: CPtr<u32>, lpReserved: CPtr<u32>, lpType: CPtr<u32>, lpData: CPtr<u8>, lpcbData: CPtr<u32>, ): i32` |
| `sockets.AF_UNSPEC` | `const AF_UNSPEC: i32 = 0` |
| `sockets.AF_INET` | `const AF_INET: i32 = 2` |
| `sockets.AF_INET6` | `const AF_INET6: i32 = 23` |
| `sockets.SOCK_STREAM` | `const SOCK_STREAM: i32 = 1` |
| `sockets.SOCK_DGRAM` | `const SOCK_DGRAM: i32 = 2` |
| `sockets.SOCK_RAW` | `const SOCK_RAW: i32 = 3` |
| `sockets.IPPROTO_IP` | `const IPPROTO_IP: i32 = 0` |
| `sockets.IPPROTO_TCP` | `const IPPROTO_TCP: i32 = 6` |
| `sockets.IPPROTO_UDP` | `const IPPROTO_UDP: i32 = 17` |
| `sockets.IPPROTO_IPV6` | `const IPPROTO_IPV6: i32 = 41` |
| `sockets.SOL_SOCKET` | `const SOL_SOCKET: i32 = 65535` |
| `sockets.SO_REUSEADDR` | `const SO_REUSEADDR: i32 = 4` |
| `sockets.SO_KEEPALIVE` | `const SO_KEEPALIVE: i32 = 8` |
| `sockets.SO_BROADCAST` | `const SO_BROADCAST: i32 = 32` |
| `sockets.SO_LINGER` | `const SO_LINGER: i32 = 128` |
| `sockets.SO_SNDBUF` | `const SO_SNDBUF: i32 = 4097` |
| `sockets.SO_RCVBUF` | `const SO_RCVBUF: i32 = 4098` |
| `sockets.SO_SNDTIMEO` | `const SO_SNDTIMEO: i32 = 4101` |
| `sockets.SO_RCVTIMEO` | `const SO_RCVTIMEO: i32 = 4102` |
| `sockets.SO_ERROR` | `const SO_ERROR: i32 = 4103` |
| `sockets.TCP_NODELAY` | `const TCP_NODELAY: i32 = 1` |
| `sockets.SD_RECEIVE` | `const SD_RECEIVE: i32 = 0` |
| `sockets.SD_SEND` | `const SD_SEND: i32 = 1` |
| `sockets.SD_BOTH` | `const SD_BOTH: i32 = 2` |
| `sockets.FIONBIO` | `const FIONBIO: u32 = 2147772030` |
| `sockets.WSAEWOULDBLOCK` | `const WSAEWOULDBLOCK: i32 = 10035` |
| `sockets.WSAEINPROGRESS` | `const WSAEINPROGRESS: i32 = 10036` |
| `sockets.WSAEADDRINUSE` | `const WSAEADDRINUSE: i32 = 10048` |
| `sockets.WSAECONNRESET` | `const WSAECONNRESET: i32 = 10054` |
| `sockets.WSAETIMEDOUT` | `const WSAETIMEDOUT: i32 = 10060` |
| `sockets.WSAECONNREFUSED` | `const WSAECONNREFUSED: i32 = 10061` |
| `sockets.POLLRDNORM` | `const POLLRDNORM: i32 = 256` |
| `sockets.POLLWRNORM` | `const POLLWRNORM: i32 = 16` |
| `sockets.POLLERR` | `const POLLERR: i32 = 1` |
| `sockets.POLLHUP` | `const POLLHUP: i32 = 2` |
| `sockets.POLLNVAL` | `const POLLNVAL: i32 = 4` |
| `sockets.WSADATA` | `struct WSADATA : Copy repr(C)` |
| `sockets.SOCKADDR` | `struct SOCKADDR : Copy repr(C)` |
| `sockets.IN_ADDR` | `struct IN_ADDR : Copy repr(C)` |
| `sockets.SOCKADDR_IN` | `struct SOCKADDR_IN : Copy repr(C)` |
| `sockets.IN6_ADDR` | `struct IN6_ADDR : Copy repr(C)` |
| `sockets.SOCKADDR_IN6` | `struct SOCKADDR_IN6 : Copy repr(C)` |
| `sockets.SOCKADDR_STORAGE` | `struct SOCKADDR_STORAGE : Copy repr(C)` |
| `sockets.ADDRINFOA` | `struct ADDRINFOA : Copy repr(C)` |
| `sockets.WSAPOLLFD` | `struct WSAPOLLFD : Copy repr(C)` |
| `sockets.WSAStartup` | `extern "C" fn WSAStartup(wVersionRequested: u16, lpWSAData: CPtr<WSADATA>): i32` |
| `sockets.WSACleanup` | `extern "C" fn WSACleanup(): i32` |
| `sockets.WSAGetLastError` | `extern "C" fn WSAGetLastError(): i32` |
| `sockets.socket` | `extern "C" fn socket(af: i32, type_: i32, protocol: i32): u64` |
| `sockets.bind` | `extern "C" fn bind(s: u64, name: CPtr<SOCKADDR>, namelen: i32): i32` |
| `sockets.listen` | `extern "C" fn listen(s: u64, backlog: i32): i32` |
| `sockets.accept` | `extern "C" fn accept(s: u64, addr: CPtr<SOCKADDR>, addrlen: CPtr<i32>): u64` |
| `sockets.connect` | `extern "C" fn connect(s: u64, name: CPtr<SOCKADDR>, namelen: i32): i32` |
| `sockets.send` | `extern "C" fn send(s: u64, buf: CPtr<CChar>, len: i32, flags: i32): i32` |
| `sockets.recv` | `extern "C" fn recv(s: u64, buf: CPtr<CChar>, len: i32, flags: i32): i32` |
| `sockets.sendto` | `extern "C" fn sendto(s: u64, buf: CPtr<CChar>, len: i32, flags: i32, to: CPtr<SOCKADDR>, tolen: i32): i32` |
| `sockets.recvfrom` | `extern "C" fn recvfrom(s: u64, buf: CPtr<CChar>, len: i32, flags: i32, from: CPtr<SOCKADDR>, fromlen: CPtr<i32>): i32` |
| `sockets.setsockopt` | `extern "C" fn setsockopt(s: u64, level: i32, optname: i32, optval: CPtr<CChar>, optlen: i32): i32` |
| `sockets.getsockopt` | `extern "C" fn getsockopt(s: u64, level: i32, optname: i32, optval: CPtr<CChar>, optlen: CPtr<i32>): i32` |
| `sockets.shutdown` | `extern "C" fn shutdown(s: u64, how: i32): i32` |
| `sockets.closesocket` | `extern "C" fn closesocket(s: u64): i32` |
| `sockets.ioctlsocket` | `extern "C" fn ioctlsocket(s: u64, cmd: i32, argp: CPtr<u32>): i32` |
| `sockets.WSAPoll` | `extern "C" fn WSAPoll(fdArray: CPtr<WSAPOLLFD>, fds: u32, timeout: i32): i32` |
| `sockets.getaddrinfo` | `extern "C" fn getaddrinfo( pNodeName: CPtr<CChar>, pServiceName: CPtr<CChar>, pHints: CPtr<ADDRINFOA>, ppResult: CPtr<CPtr<ADDRINFOA>>, ): i32` |
| `sockets.freeaddrinfo` | `extern "C" fn freeaddrinfo(pAddrInfo: CPtr<ADDRINFOA>)` |
| `sync.CRITICAL_SECTION` | `struct CRITICAL_SECTION : Copy repr(C)` |
| `sync.CreateMutexW` | `extern "C" fn CreateMutexW(lpMutexAttributes: CPtr<CVoid>, bInitialOwner: i32, lpName: CPtr<u16>): i64` |
| `sync.ReleaseMutex` | `extern "C" fn ReleaseMutex(hMutex: i64): i32` |
| `sync.CreateSemaphoreW` | `extern "C" fn CreateSemaphoreW( lpSemaphoreAttributes: CPtr<CVoid>, lInitialCount: i32, lMaximumCount: i32, lpName: CPtr<u16>, ): i64` |
| `sync.ReleaseSemaphore` | `extern "C" fn ReleaseSemaphore(hSemaphore: i64, lReleaseCount: i32, lpPreviousCount: CPtr<i32>): i32` |
| `sync.InitializeCriticalSection` | `extern "C" fn InitializeCriticalSection(lpCriticalSection: CPtr<CRITICAL_SECTION>)` |
| `sync.DeleteCriticalSection` | `extern "C" fn DeleteCriticalSection(lpCriticalSection: CPtr<CRITICAL_SECTION>)` |
| `sync.EnterCriticalSection` | `extern "C" fn EnterCriticalSection(lpCriticalSection: CPtr<CRITICAL_SECTION>)` |
| `sync.TryEnterCriticalSection` | `extern "C" fn TryEnterCriticalSection(lpCriticalSection: CPtr<CRITICAL_SECTION>): i32` |
| `sync.LeaveCriticalSection` | `extern "C" fn LeaveCriticalSection(lpCriticalSection: CPtr<CRITICAL_SECTION>)` |
| `sync.Sleep` | `extern "C" fn Sleep(dwMilliseconds: u32)` |
| `types.FALSE` | `const FALSE: i32 = 0` |
| `types.TRUE` | `const TRUE: i32 = 1` |
| `types.INVALID_HANDLE_VALUE` | `const INVALID_HANDLE_VALUE: i32 = -1` |
| `types.INVALID_SOCKET` | `const INVALID_SOCKET: u64 = 18446744073709551615` |
| `types.S_OK` | `const S_OK: i32 = 0` |
| `types.S_FALSE` | `const S_FALSE: i32 = 1` |
| `types.E_FAIL` | `const E_FAIL: u32 = 2147500037` |
| `types.E_INVALIDARG` | `const E_INVALIDARG: u32 = 2147942487` |
| `types.E_NOINTERFACE` | `const E_NOINTERFACE: u32 = 2147500034` |
| `types.E_OUTOFMEMORY` | `const E_OUTOFMEMORY: u32 = 2147942414` |
| `types.ERROR_SUCCESS` | `const ERROR_SUCCESS: u32 = 0` |
| `types.ERROR_FILE_NOT_FOUND` | `const ERROR_FILE_NOT_FOUND: u32 = 2` |
| `types.ERROR_PATH_NOT_FOUND` | `const ERROR_PATH_NOT_FOUND: u32 = 3` |
| `types.ERROR_ACCESS_DENIED` | `const ERROR_ACCESS_DENIED: u32 = 5` |
| `types.ERROR_INVALID_HANDLE` | `const ERROR_INVALID_HANDLE: u32 = 6` |
| `types.ERROR_NOT_ENOUGH_MEMORY` | `const ERROR_NOT_ENOUGH_MEMORY: u32 = 8` |
| `types.ERROR_INVALID_PARAMETER` | `const ERROR_INVALID_PARAMETER: u32 = 87` |
| `types.ERROR_INSUFFICIENT_BUFFER` | `const ERROR_INSUFFICIENT_BUFFER: u32 = 122` |
| `types.ERROR_ALREADY_EXISTS` | `const ERROR_ALREADY_EXISTS: u32 = 183` |
| `types.ERROR_MORE_DATA` | `const ERROR_MORE_DATA: u32 = 234` |
| `types.ERROR_NO_MORE_ITEMS` | `const ERROR_NO_MORE_ITEMS: u32 = 259` |
| `types.ERROR_OPERATION_ABORTED` | `const ERROR_OPERATION_ABORTED: u32 = 995` |
| `types.ERROR_IO_PENDING` | `const ERROR_IO_PENDING: u32 = 997` |
| `types.HANDLE` | `type HANDLE = i64` |
| `types.HWND` | `type HWND = i64` |
| `types.HMODULE` | `type HMODULE = i64` |
| `types.HKEY` | `type HKEY = i64` |
| `types.SOCKET` | `type SOCKET = u64` |
| `types.DWORD` | `type DWORD = u32` |
| `types.WORD` | `type WORD = u16` |
| `types.BOOL` | `type BOOL = i32` |
| `types.BYTE` | `type BYTE = u8` |
| `types.HRESULT` | `type HRESULT = i32` |
| `types.NTSTATUS` | `type NTSTATUS = i32` |
| `types.LSTATUS` | `type LSTATUS = i32` |
| `types.ULONG_PTR` | `type ULONG_PTR = u64` |
| `types.SIZE_T` | `type SIZE_T = usize` |
| `types.GetLastError` | `extern "C" fn GetLastError(): DWORD` |
| `types.SetLastError` | `extern "C" fn SetLastError(dwErrCode: DWORD)` |
| `types.CloseHandle` | `extern "C" fn CloseHandle(hObject: HANDLE): BOOL` |
| `types.GetCurrentProcess` | `extern "C" fn GetCurrentProcess(): HANDLE` |
| `types.GetCurrentProcessId` | `extern "C" fn GetCurrentProcessId(): DWORD` |
| `types.GetCurrentThreadId` | `extern "C" fn GetCurrentThreadId(): DWORD` |
| `windows.WINDOWS_BINDINGS_VERSION` | `const WINDOWS_BINDINGS_VERSION: str = "0.1.0"` |
