@echo off
rem Build whisper.cpp pour la distribution (portable, D24) : backends chargés à la demande (GGML_BACKEND_DL),
rem toutes les variantes CPU (SSE4.2 / AVX / AVX2 / AVX-512, choix au lancement), Vulkan en option.
rem Sans pilote Vulkan, ggml-vulkan.dll ne se charge pas et l'app reste sur le processeur.
set T=C:\dev\Whisper_soft\.tools
set CMAKE=%T%\cmake-4.5.2-windows-x86_64\bin\cmake.exe
set PATH=%T%\vk\Library\bin;%PATH%
"%CMAKE%" -S %T%\whisper.cpp -B %T%\build-dl -G "Visual Studio 17 2022" -A x64 ^
  -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_NATIVE=OFF -DGGML_VULKAN=ON ^
  -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_SDL2=OFF -DBUILD_SHARED_LIBS=ON ^
  -DVulkan_INCLUDE_DIR=%T%\vk\headers\include -DVulkan_LIBRARY=%T%\vk\Library\lib\vulkan-1.lib ^
  -DVulkan_GLSLC_EXECUTABLE=%T%\vk\Library\bin\glslc.exe -DSPIRV-Headers_DIR=%T%\vk\spirv\share\cmake\SPIRV-Headers || exit /b 1
"%CMAKE%" --build %T%\build-dl --config Release -j 8 || exit /b 2
echo BUILD_OK
