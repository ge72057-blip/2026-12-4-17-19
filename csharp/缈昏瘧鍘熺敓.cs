using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Text.Json;

// 建议放在核心项目 ZUI/Translation/ 下，而不是 Modes/Entertainment/ 里：
// 现在先由"翻译"子应用来用，以后会变成浏览器、歌词等直接调用的底层功能。
namespace ZUI.Translation;

public sealed class 翻译异常(string 消息) : Exception(消息);

/// <summary>对 zui_translator 原生库的最底层调用。Windows 加载 zui_translator.dll，安卓加载 libzui_translator.so。</summary>
internal static class 翻译原生
{
    private const string 库名 = "zui_translator";
    private const CallingConvention 约定 = CallingConvention.Cdecl;

    [DllImport(库名, EntryPoint = "zt_open", CallingConvention = 约定)]
    internal static extern IntPtr 打开(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 内置目录,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? 磁盘目录,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 数据目录);

    [DllImport(库名, EntryPoint = "zt_close", CallingConvention = 约定)]
    internal static extern void 关闭(IntPtr 句柄);

    [DllImport(库名, EntryPoint = "zt_free_string", CallingConvention = 约定)]
    internal static extern void 释放字符串(IntPtr 指针);

    [DllImport(库名, EntryPoint = "zt_last_error", CallingConvention = 约定)]
    internal static extern IntPtr 最近错误();

    [DllImport(库名, EntryPoint = "zt_languages", CallingConvention = 约定)]
    internal static extern IntPtr 语言列表(IntPtr 句柄);

    [DllImport(库名, EntryPoint = "zt_translate", CallingConvention = 约定)]
    internal static extern IntPtr 翻译(
        IntPtr 句柄,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 源语言,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 目标语言,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 文本);

    [DllImport(库名, EntryPoint = "zt_translate_html", CallingConvention = 约定)]
    internal static extern IntPtr 翻译Html(
        IntPtr 句柄,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 源语言,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 目标语言,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 片段Json);

    [DllImport(库名, EntryPoint = "zt_detect", CallingConvention = 约定)]
    internal static extern IntPtr 检测语言(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 文本,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? 提示语言);

    // 仅在编译时带了 --features dictionary 才存在
    [DllImport(库名, EntryPoint = "zt_lookup", CallingConvention = 约定)]
    internal static extern IntPtr 查词(
        IntPtr 句柄,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 语言,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 词);

    [DllImport(库名, EntryPoint = "zt_cancel", CallingConvention = 约定)]
    internal static extern void 取消(IntPtr 句柄);

    [DllImport(库名, EntryPoint = "zt_install_begin", CallingConvention = 约定)]
    internal static extern IntPtr 开始安装(
        IntPtr 句柄,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 语言,
        int 功能,
        out IntPtr 安装句柄);

    [DllImport(库名, EntryPoint = "zt_install_done", CallingConvention = 约定)]
    internal static extern IntPtr 任务完成(IntPtr 安装句柄, int 序号);

    [DllImport(库名, EntryPoint = "zt_install_commit", CallingConvention = 约定)]
    internal static extern IntPtr 提交安装(IntPtr 句柄, IntPtr 安装句柄);

    [DllImport(库名, EntryPoint = "zt_install_free", CallingConvention = 约定)]
    internal static extern void 释放安装(IntPtr 安装句柄);

    [DllImport(库名, EntryPoint = "zt_install_cleanup", CallingConvention = 约定)]
    internal static extern IntPtr 清理未完成安装(IntPtr 句柄);

    [DllImport(库名, EntryPoint = "zt_delete", CallingConvention = 约定)]
    internal static extern IntPtr 删除(
        IntPtr 句柄,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string 语言,
        int 功能);

    internal static string 读取并释放(IntPtr 指针)
    {
        if (指针 == IntPtr.Zero) return "";
        try { return Marshal.PtrToStringUTF8(指针) ?? ""; }
        finally { 释放字符串(指针); }
    }

    /// <summary>解析 {"ok":..,"data":..}，失败时抛 翻译异常，成功时返回 data（已脱离原文档，可安全使用）。</summary>
    internal static JsonElement 取数据(IntPtr 指针)
    {
        var 文本 = 读取并释放(指针);
        if (文本.Length == 0) throw new 翻译异常("原生库返回了空结果");
        using var 文档 = JsonDocument.Parse(文本);
        var 根 = 文档.RootElement;
        if (!根.GetProperty("ok").GetBoolean())
            throw new 翻译异常(根.GetProperty("error").GetString() ?? "未知错误");
        return 根.GetProperty("data").Clone();
    }
}

public enum 语言包类型 { 核心 = 0, 词典 = 1, 朗读 = 2 }

public sealed record 语言信息(
    string 代码, string 名称, string 短名称,
    bool 可从英文翻译, bool 可译成英文,
    long 核心大小, bool 核心已安装,
    long 词典大小, bool 词典已安装,
    long 朗读大小);

public sealed record 检测结果(string 语言, bool 可靠, int 置信度);

/// <summary>一个词性下的若干义项；每个义项的释义是若干行文字。</summary>
public sealed record 词义(string 词性, IReadOnlyList<IReadOnlyList<string>> 释义);

/// <param name="来源">1=该语言自己的释义；2=英文释义；3=两者都有（条目[0]为本语言，条目[1]为英文）。</param>
public sealed record 词条(string 词, int 来源, string? 读音, IReadOnlyList<string> 断音,
    IReadOnlyList<string> 重定向, IReadOnlyList<IReadOnlyList<词义>> 条目);

public sealed class 翻译引擎 : IDisposable
{
    private IntPtr _句柄;

    private 翻译引擎(IntPtr 句柄) => _句柄 = 句柄;

    internal IntPtr 句柄 => _句柄 == IntPtr.Zero ? throw new ObjectDisposedException(nameof(翻译引擎)) : _句柄;

    /// <param name="内置目录Json">随软件带的语言目录（安卓翻译应用里的 index_v7.json 的内容）。</param>
    /// <param name="磁盘目录Json">可选，比内置更新的语言目录。</param>
    /// <param name="数据目录">语言包安装目录，需要可写。</param>
    public static 翻译引擎 打开(string 内置目录Json, string? 磁盘目录Json, string 数据目录)
    {
        Directory.CreateDirectory(数据目录);
        var 句柄 = 翻译原生.打开(内置目录Json, 磁盘目录Json, 数据目录);
        if (句柄 == IntPtr.Zero)
            throw new 翻译异常(翻译原生.读取并释放(翻译原生.最近错误()));
        return new 翻译引擎(句柄);
    }

    public IReadOnlyList<语言信息> 语言列表()
    {
        var 数据 = 翻译原生.取数据(翻译原生.语言列表(句柄));
        var 结果 = new List<语言信息>();
        foreach (var e in 数据.EnumerateArray())
            结果.Add(new 语言信息(
                e.GetProperty("code").GetString() ?? "",
                e.GetProperty("name").GetString() ?? "",
                e.GetProperty("short_name").GetString() ?? "",
                e.GetProperty("from_english").GetBoolean(),
                e.GetProperty("to_english").GetBoolean(),
                e.GetProperty("core_size").GetInt64(),
                e.GetProperty("core_installed").GetBoolean(),
                e.GetProperty("dict_size").GetInt64(),
                e.GetProperty("dict_installed").GetBoolean(),
                e.GetProperty("tts_size").GetInt64()));
        return 结果;
    }

    /// <summary>翻译一段文字。耗时操作，请在后台线程调用。</summary>
    public string 翻译(string 源语言, string 目标语言, string 文本)
        => 翻译原生.取数据(翻译原生.翻译(句柄, 源语言, 目标语言, 文本)).GetString() ?? "";

    /// <summary>翻译一组 HTML 片段（保留标签），返回同样数量的译文。</summary>
    public IReadOnlyList<string> 翻译Html片段(string 源语言, string 目标语言, IReadOnlyList<string> 片段)
    {
        var 数据 = 翻译原生.取数据(翻译原生.翻译Html(句柄, 源语言, 目标语言, JsonSerializer.Serialize(片段)));
        return 数据.EnumerateArray().Select(x => x.GetString() ?? "").ToList();
    }

    public 检测结果? 检测语言(string 文本, string? 提示语言 = null)
    {
        var 数据 = 翻译原生.取数据(翻译原生.检测语言(文本, 提示语言));
        if (数据.ValueKind == JsonValueKind.Null) return null;
        return new 检测结果(
            数据.GetProperty("language").GetString() ?? "",
            数据.GetProperty("reliable").GetBoolean(),
            数据.GetProperty("confidence").GetInt32());
    }

    /// <summary>查词；找不到返回 null；编译时没带词典功能会抛 翻译异常。</summary>
    public 词条? 查词(string 语言, string 词)
    {
        IntPtr 返回;
        try { 返回 = 翻译原生.查词(句柄, 语言, 词); }
        catch (EntryPointNotFoundException) { throw new 翻译异常("此版本的原生库没有编入词典功能"); }
        var 数据 = 翻译原生.取数据(返回);
        if (数据.ValueKind == JsonValueKind.Null) return null;

        static List<string> 字符串数组(JsonElement 元素) =>
            元素.EnumerateArray().Select(x => x.GetString() ?? "").ToList();

        var 条目 = new List<IReadOnlyList<词义>>();
        foreach (var 条 in 数据.GetProperty("entries").EnumerateArray())
        {
            var 义项 = new List<词义>();
            foreach (var s in 条.GetProperty("senses").EnumerateArray())
            {
                var 释义 = s.GetProperty("glosses").EnumerateArray()
                    .Select(g => (IReadOnlyList<string>)字符串数组(g)).ToList();
                义项.Add(new 词义(s.GetProperty("pos").GetString() ?? "", 释义));
            }
            条目.Add(义项);
        }
        var 读音 = 数据.GetProperty("sounds");
        return new 词条(
            数据.GetProperty("word").GetString() ?? 词,
            数据.GetProperty("tag").GetInt32(),
            读音.ValueKind == JsonValueKind.String ? 读音.GetString() : null,
            字符串数组(数据.GetProperty("hyphenations")),
            字符串数组(数据.GetProperty("redirects")),
            条目);
    }

    public void 取消() { if (_句柄 != IntPtr.Zero) 翻译原生.取消(_句柄); }

    public void 清理未完成安装() => 翻译原生.取数据(翻译原生.清理未完成安装(句柄));

    public void 删除语言包(string 语言, 语言包类型 类型 = 语言包类型.核心)
        => 翻译原生.取数据(翻译原生.删除(句柄, 语言, (int)类型));

    public 安装会话 开始安装(string 语言, 语言包类型 类型 = 语言包类型.核心)
    {
        var 返回 = 翻译原生.开始安装(句柄, 语言, (int)类型, out var 安装句柄);
        var 数据 = 翻译原生.取数据(返回);
        return new 安装会话(this, 安装句柄, 数据);
    }

    public void Dispose()
    {
        var 句柄 = Interlocked.Exchange(ref _句柄, IntPtr.Zero);
        if (句柄 != IntPtr.Zero) 翻译原生.关闭(句柄);
    }
}

public sealed record 安装任务(int 序号, string 包名, string 地址, long 大小, string 类型, string 路径, string 编码, string? 解压目录);

/// <summary>一次语言包安装。下载由这里用 HttpClient 完成，放到原生库指定的位置，再由原生库统一提交。</summary>
public sealed class 安装会话 : IDisposable
{
    private readonly 翻译引擎 _引擎;
    private IntPtr _安装句柄;

    public long 总大小 { get; }
    public IReadOnlyList<安装任务> 任务 { get; }

    internal 安装会话(翻译引擎 引擎, IntPtr 安装句柄, JsonElement 数据)
    {
        _引擎 = 引擎;
        _安装句柄 = 安装句柄;
        总大小 = 数据.GetProperty("total_size").GetInt64();
        var 列表 = new List<安装任务>();
        foreach (var t in 数据.GetProperty("tasks").EnumerateArray())
        {
            var 类型 = t.GetProperty("kind").GetString() ?? "file";
            列表.Add(new 安装任务(
                t.GetProperty("index").GetInt32(),
                t.GetProperty("pack_id").GetString() ?? "",
                t.GetProperty("url").GetString() ?? "",
                t.GetProperty("size_bytes").GetInt64(),
                类型,
                t.GetProperty("path").GetString() ?? "",
                类型 == "file" ? (t.GetProperty("encoding").GetString() ?? "identity") : "identity",
                类型 == "zip" ? t.GetProperty("unpack_dir").GetString() : null));
        }
        任务 = 列表;
    }

    /// <param name="进度">0～1，按已下载字节数估算。</param>
    public async Task 执行Async(HttpClient http, IProgress<double>? 进度 = null, CancellationToken 取消 = default)
    {
        if (_安装句柄 == IntPtr.Zero) throw new ObjectDisposedException(nameof(安装会话));
        long 已完成 = 0;
        var 总 = Math.Max(1L, 总大小);

        foreach (var 任务项 in 任务)
        {
            取消.ThrowIfCancellationRequested();
            Directory.CreateDirectory(Path.GetDirectoryName(任务项.路径)!);
            var 临时 = 任务项.路径 + ".part";

            using (var 响应 = await http.GetAsync(任务项.地址, HttpCompletionOption.ResponseHeadersRead, 取消))
            {
                响应.EnsureSuccessStatusCode();
                await using var 来源 = await 响应.Content.ReadAsStreamAsync(取消);
                await using var 目标 = File.Create(临时);
                var 缓冲 = new byte[81920];
                int 读;
                while ((读 = await 来源.ReadAsync(缓冲, 取消)) > 0)
                {
                    await 目标.WriteAsync(缓冲.AsMemory(0, 读), 取消);
                    已完成 += 读;
                    进度?.Report(Math.Min(1.0, (double)已完成 / 总));
                }
            }

            if (File.Exists(任务项.路径)) File.Delete(任务项.路径);
            if (任务项.类型 == "file" && 任务项.编码 == "gzip")
            {
                await using (var gz = new GZipStream(File.OpenRead(临时), CompressionMode.Decompress))
                await using (var 输出 = File.Create(任务项.路径))
                    await gz.CopyToAsync(输出, 取消);
                File.Delete(临时);
            }
            else
            {
                File.Move(临时, 任务项.路径);
                if (任务项.类型 == "zip")
                    ZipFile.ExtractToDirectory(任务项.路径, 任务项.解压目录!, overwriteFiles: true);
            }

            翻译原生.取数据(翻译原生.任务完成(_安装句柄, 任务项.序号));
        }

        翻译原生.取数据(翻译原生.提交安装(_引擎.句柄, _安装句柄));
        进度?.Report(1.0);
    }

    public void Dispose()
    {
        var 句柄 = Interlocked.Exchange(ref _安装句柄, IntPtr.Zero);
        if (句柄 != IntPtr.Zero) 翻译原生.释放安装(句柄);
    }
}
