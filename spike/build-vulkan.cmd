@echo off
rem Build whisper.cpp avec le backend Vulkan (sans SDK Vulkan : en-têtes Khronos + loader et glslc conda-forge)
set T=C:\dev\Whisper_soft\.tools
set CMAKE=%T%\cmake-4.5.2-windows-x86_64\bin\cmake.exe
set PATH=%T%\vk\Library\bin;%PATH%
"%CMAKE%" -S %T%\whisper.cpp -B %T%\build-vk -G "Visual Studio 17 2022" -A x64 ^
  -DGGML_VULKAN=ON -DGGML_NATIVE=ON -DWHISPER_BUILD_TESTS=OFF -DWHISPER_SDL2=OFF -DBUILD_SHARED_LIBS=ON ^
  -DVulkan_INCLUDE_DIR=%T%\vk\headers\include -DVulkan_LIBRARY=%T%\vk\Library\lib\vulkan-1.lib ^
  -DVulkan_GLSLC_EXECUTABLE=%T%\vk\Library\bin\glslc.exe -DSPIRV-Headers_DIR=%T%\vk\spirv\share\cmake\SPIRV-Headers || exit /b 1
"%CMAKE%" --build %T%\build-vk --config Release -j 8 --target whisper-cli whisper-bench || exit /b 2
echo BUILD_OK
