# `windows`

Raw Win32 API C ABI bindings for Carrot, generated with `carrot bindgen` from C headers and checked in per module.

```carrot
use windows
```

## Modules

- `windows.types` — core Win32 handle/status types (`HANDLE`, `DWORD`, `BOOL`, `HRESULT`, `SOCKET`, `INVALID_HANDLE_VALUE`, `GetLastError`, `SetLastError`, `CloseHandle`).
- `windows.fs` — Win32 file system and directory watching (`CreateFileW`, `ReadFile`, `WriteFile`, `DeleteFileW`, `MoveFileExW`, `ReadDirectoryChangesW`, `CreateEventW`, `ResetEvent`, `WaitForSingleObject`, `GetOverlappedResult`, `CancelIoEx`, `OVERLAPPED`, `FILE_NOTIFY_INFORMATION`, `WIN32_FIND_DATAW`).
- `windows.console` — Win32 console (`GetStdHandle`, `GetConsoleMode`, `SetConsoleMode`, `ReadConsoleW`, `WriteConsoleW`, `GetConsoleScreenBufferInfo`, `COORD`, `SMALL_RECT`, `CONSOLE_SCREEN_BUFFER_INFO`).
- `windows.registry` — Win32 registry (`RegOpenKeyExW`, `RegCreateKeyExW`, `RegCloseKey`, `RegQueryValueExW`, `RegSetValueExW`, `RegDeleteValueW`, `RegDeleteKeyW`, `HKEY_*`, `KEY_*`, `REG_*`).
- `windows.sockets` — Winsock2 (`WSAStartup`, `WSACleanup`, `WSAGetLastError`, `socket`, `bind`, `listen`, `accept`, `connect`, `send`, `recv`, `setsockopt`, `getsockopt`, `shutdown`, `closesocket`, `WSAPoll`, `WSADATA`, `SOCKADDR*`, `ADDRINFOA`).
- `windows.com` — COM basics (`CoInitializeEx`, `CoUninitialize`, `CoCreateInstance`, `CoTaskMemAlloc`, `CoTaskMemFree`, `CLSIDFromString`, `StringFromGUID2`, `GUID`, `COINIT_*`, `CLSCTX_*`).
- `windows.winmm` — WinMM waveform audio (`waveOut*`, `waveIn*`, `WAVEFORMATEX_PACKED`, `WAVEHDR`, `WAVEOUTCAPSW`, `WAVEINCAPSW`, `MMTIME`, `WAVE_FORMAT_*`, `CALLBACK_*`, `WHDR_*`, `MMSYSERR_*`).
- `windows.wasapi` — WASAPI GUIDs (`CLSID_MMDeviceEnumerator`, `IID_IMMDevice*`, `IID_IAudio*`, `KSDATAFORMAT_SUBTYPE_*`), `WAVEFORMATEXTENSIBLE_PACKED`, `PROPERTYKEY`, `AUDCLNT_*`, `E_RENDER`/`E_CAPTURE`, and COM vtable slot indices.

All `extern "C"` functions are raw bindings and require `unsafe` to call. Structs carry compile-time `size()` and `align()` assertions matching the 64-bit Windows C ABI.
