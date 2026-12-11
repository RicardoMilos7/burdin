# `windows`

Raw Win32 API C ABI bindings for Burdin, generated with `burdin bindgen` from C headers and checked in per module.

```burdin
use windows
```

## Modules

- `windows.types` — core Win32 handle/status types (`HANDLE`, `DWORD`, `BOOL`, `HRESULT`, `SOCKET`, `INVALID_HANDLE_VALUE`, `GetLastError`, `SetLastError`, `CloseHandle`).
- `windows.fs` — Win32 file system and directory watching (`CreateFileW`, `ReadFile`, `WriteFile`, `DeleteFileW`, `MoveFileExW`, `ReadDirectoryChangesW`, `CreateEventW`, `ResetEvent`, `WaitForSingleObject`, `GetOverlappedResult`, `CancelIoEx`, `OVERLAPPED`, `FILE_NOTIFY_INFORMATION`, `WIN32_FIND_DATAW`).
- `windows.console` — Win32 console (`GetStdHandle`, `GetConsoleMode`, `SetConsoleMode`, `ReadConsoleW`, `WriteConsoleW`, `GetConsoleScreenBufferInfo`, `COORD`, `SMALL_RECT`, `CONSOLE_SCREEN_BUFFER_INFO`).
- `windows.registry` — Win32 registry (`RegOpenKeyExW`, `RegCreateKeyExW`, `RegCloseKey`, `RegQueryValueExW`, `RegSetValueExW`, `RegDeleteValueW`, `RegDeleteKeyW`, `HKEY_*`, `KEY_*`, `REG_*`).
- `windows.sockets` — Winsock2 (`WSAStartup`, `WSACleanup`, `WSAGetLastError`, `socket`, `bind`, `listen`, `accept`, `connect`, `send`, `recv`, `setsockopt`, `getsockopt`, `shutdown`, `closesocket`, `WSAPoll`, `WSADATA`, `SOCKADDR*`, `ADDRINFOA`).
- `windows.com` — COM basics (`CoInitializeEx`, `CoUninitialize`, `CoCreateInstance`, `CoTaskMemAlloc`, `CoTaskMemFree`, `CLSIDFromString`, `StringFromGUID2`, `GUID`, `COINIT_*`, `CLSCTX_*`).

All `extern "C"` functions are raw bindings and require `unsafe` to call. Structs carry compile-time `size()` and `align()` assertions matching the 64-bit Windows C ABI.
