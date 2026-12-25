# LineSumSpeech（可选离线组件）

在项目根目录用 Windows x64 MSVC 工具链构建，沿用根目录 .cargo/config.toml 的静态运行库配置：

    cargo build --release --locked
    cargo build --manifest-path speech-engine/Cargo.toml --release --locked

将第二条命令生成的 speech-engine/target/release/LineSumSpeech.exe 放在主程序旁的 speech 子目录。若设置了 CARGO_TARGET_DIR，两条命令的产物都在它的 release 子目录。首次构建组件时由 sherpa-onnx-sys 获取匹配的 CPU 静态库，可通过 SHERPA_ONNX_ARCHIVE_DIR 指定已下载归档的目录。分发时附带 sherpa-onnx、ONNX Runtime 等第三方许可和声明。无需 Python 或系统级安装，不随程序分发模型。

主程序的在线路线不依赖本组件。在本机首次收到需要离线识别的片段时才启动子进程。组件使用用户指定的模型目录作为工作目录，参数依次为 sense、模型名、词表名，或 zip、编码器、解码器、连接器、词表名。仅在加载成功后输出一行 READY。每段从标准输入读取 4 字节小端样本数与相应的 16 kHz 单声道有符号 16 位小端 PCM，向标准输出写一行 JSON 字符串。一次录音期间复用同一模型，各片段独立解码。音频不写入文件。无监听端口，也不接收在线服务凭据。

验证：在项目根目录执行 cargo test --locked。人工冒烟测试可使用官方模型归档的 test_wavs/zh.wav（SenseVoice）及 test_wavs/0.wav（Zipformer），向同一进程连续发送两遍样例并核对返回两份非空、一致的识别文本。使用步骤见[中文使用手册 · 语音输入](../README.zh-CN.md#语音输入)。
