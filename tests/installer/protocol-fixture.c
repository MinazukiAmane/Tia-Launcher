#include <windows.h>
#include <wchar.h>

static void mark(const wchar_t *name) {
    if (!GetEnvironmentVariableW(L"TIA_SMOKE_ROOT", NULL, 0)) return;
    HANDLE file = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file != INVALID_HANDLE_VALUE) CloseHandle(file);
}

int wmain(int argc, wchar_t **argv) {
    if (argc != 3 || wcscmp(argv[1], L"--installer-ui")) {
        mark(L"C:\\tia-fixture-restarted");
        return 0;
    }
    mark(L"C:\\tia-fixture-setup-opened");
    wchar_t config[MAX_PATH], request[MAX_PATH], state[MAX_PATH], ui[MAX_PATH];
    wchar_t directory[MAX_PATH], operation[32], pid[32], phase[32];
    swprintf(config, MAX_PATH, L"%ls\\config.ini", argv[2]);
    swprintf(request, MAX_PATH, L"%ls\\request.ini", argv[2]);
    swprintf(state, MAX_PATH, L"%ls\\state.ini", argv[2]);
    swprintf(ui, MAX_PATH, L"%ls\\ui.ini", argv[2]);
    GetPrivateProfileStringW(L"Setup", L"Directory", L"", directory, MAX_PATH, config);
    GetPrivateProfileStringW(L"Setup", L"Operation", L"install", operation, 32, config);
    unsigned int parent = GetPrivateProfileIntW(L"Setup", L"Parent", 0, config);
    unsigned int size = GetPrivateProfileIntW(L"Setup", L"RequiredKB", 0, config);
    HANDLE process = OpenProcess(SYNCHRONIZE, FALSE, parent);
    if (!process) return 5;
    CloseHandle(process);
    if (!wcscmp(operation, L"install") && !size) return 6;
    swprintf(pid, 32, L"%lu", GetCurrentProcessId());
    WritePrivateProfileStringW(L"Setup", L"PID", pid, ui);
    WritePrivateProfileStringW(L"Setup", L"Directory", directory, request);
    WritePrivateProfileStringW(L"Setup", L"Language", L"en", request);
    WritePrivateProfileStringW(L"Setup", L"Action", operation, request);
    for (int i = 0; i < 1200; ++i) {
        GetPrivateProfileStringW(L"Setup", L"Phase", L"", phase, 32, state);
        if (!wcscmp(phase, L"complete")) {
            WritePrivateProfileStringW(L"Setup", L"Action", L"cancel", request);
            return 0;
        }
        if (!wcscmp(phase, L"failed")) return 3;
        Sleep(100);
    }
    return 4;
}
