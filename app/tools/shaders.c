/* Compiles GPUI's shaders with Microsoft's compiler, under Wine: shaders.exe shaders.hlsl outdir d3dcompiler_47.dll. Build it with x86_64-w64-mingw32-gcc -DCOBJMACROS. */
#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>
typedef HRESULT (WINAPI *Fn)(LPCVOID, SIZE_T, LPCSTR, const D3D_SHADER_MACRO*, ID3DInclude*, LPCSTR, LPCSTR, UINT, UINT, ID3DBlob**, ID3DBlob**);
int main(int c, char **v) {
  static char src[1 << 20]; FILE *f = fopen(v[1], "rb"); size_t n = fread(src, 1, sizeof src, f); fclose(f);
  Fn go = (Fn)(void*)GetProcAddress(LoadLibraryA(v[3]), "D3DCompile"); if (!go) { puts("no compiler"); return 1; }
  const char *names[] = {"quad","opaque_quad","shadow","path_tile","underline","monochrome_sprite","subpixel_sprite","polychrome_sprite","art","film"}; /* art shares the vertices of quad */
  for (int i = 0; i < 20; i++) { if (i == 16) continue; char e[80], o[400]; ID3DBlob *b = 0, *x = 0; int vs = i % 2 == 0;
    sprintf(e, "%s_%s", names[i / 2], vs ? "vertex" : "fragment");
    HRESULT h = go(src, n, 0, 0, 0, e, vs ? "vs_4_1" : "ps_4_1", D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &b, &x);
    if (h < 0) { printf("%s: %08lx %s\n", e, h, x ? (char*)ID3D10Blob_GetBufferPointer(x) : ""); return 1; }
    sprintf(o, "%s\\%s_%s.cso", v[2], names[i / 2], vs ? "vs" : "ps"); f = fopen(o, "wb"); fwrite(ID3D10Blob_GetBufferPointer(b), 1, ID3D10Blob_GetBufferSize(b), f); fclose(f);
    printf("%s %lu\n", o, (unsigned long)ID3D10Blob_GetBufferSize(b)); }
  return 0; }
