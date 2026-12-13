using System.Buffers;
using System.Text;
using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks.Tests;

// The strings suite's strings are those of the TypeScript generator, which printed these, and every
// codec reads back each shape's strings exactly, as the suite checks before it times a codec.
// RoundTripTests runs the benchmarks' checks, which share the static Sink.
public class StringsTests
{
    /// <summary>
    /// Each shape's name, the length of each of its strings in UTF-8, the first 16 characters of its
    /// first and last strings, and a 32-bit hash of every string's UTF-16 code units, as the TypeScript
    /// suite's <c>shapes.ts</c> made them, of its own shapes and of its generator with the same
    /// parameters for the others
    /// </summary>
    public static TheoryData<string, int, string, string, uint> TypeScriptShapes =>
        new()
        {
            { "empty", 0, "", "", 0 },
            { "8 chars of ASCII", 8, "2I8eEZQc", "6rnqRJMx", 2_912_978_722 },
            { "8 chars, one of 2 bytes", 9, "2FsêeXxp", "2UIùlb8a", 2_494_250_299 },
            { "16 chars of ASCII", 16, "2Yla1TvXXAM51Mvn", "a7byQh2UCea3Gx9T", 841_955_873 },
            { "16 chars, two of 2 bytes", 18, "2LæWnMrC7PiãrPpC", "QyãeALzQ9abìScwe", 1_042_049_090 },
            { "15 chars, one of 4 bytes", 18, "2MPZTRA😢FaUr9Oq", "Gd5bUPd😸Ee9Pc0d", 226_228_724 },
            { "8 chars of 3 bytes", 24, "鑜硝輸熔翷铀搶榁", "劼甙寡螎奇媰昚痘", 3_768_581_072 },
            { "10 chars of 3 bytes", 30, "鑽恍亮畐廾鰽甘虑俰訌", "戠栞除鲑槉杭鯰橗译釴", 3_650_972_011 },
            { "31 chars, last of 2 bytes", 32, "2VGBSOLG6JrrCjwD", "qT1SinyoDERTMlpe", 4_224_733_902 },
            { "32 chars of ASCII", 32, "2WgxnHUMGp0eUivR", "bn1maI1CNjgr1aEb", 2_197_417_048 },
            { "11 chars of 3 bytes", 33, "鑾憐翷烠螯郯榶葌熇灝捯", "暃癗荟曕帼鈝呷袯瘞晀枴", 1_170_903_068 },
            { "33 chars of ASCII", 33, "2OC9KSUHzW0k790o", "IvLYCaLHN6WjJX8z", 931_439_320 },
            { "33 chars, last of 2 bytes", 34, "2TJrpVQNn1odLCT5", "hct6v7McpNq4RY4z", 4_121_037_978 },
            { "42 chars of ASCII", 42, "219ZJ7QQ0kmmPPny", "pE7eGvnE6Pr01hAI", 2_400_729_576 },
            { "43 chars of ASCII", 43, "22yWg0KPQGPAgPoP", "lKaHZpxWavSNHSHG", 510_441_426 },
            { "64 chars of ASCII", 64, "2KFSvFGoWt7S3frn", "WddiCwQFpJdGynPK", 1_948_179_883 },
            { "32 chars of 3 bytes", 96, "鑢簠坶腻鄇蓩耗妃觰鷨滅钏椾匌挊鷝", "鉨亻璂烱檇堖敪侘寧騐贄焎鱚湤崇睭", 2_612_959_015 },
            { "42 chars of 3 bytes", 126, "鑻壍玩釰受莃業盐峦珵肞梄御鋗枳艆", "枕禂神瘩跹袿誋耰灢諲嶞骃壹鯫鋬溄", 4_133_442_955 },
            { "128 chars of ASCII", 128, "28vvLPrygwliEBU8", "2UYsDlDoigobNjmt", 571_191_173 },
            { "43 chars of 3 bytes", 129, "鑼娏閧赿绖硉燃纏榍遴懠剌稂醶椳炋", "酬賜虯哝燽喏佶圼焵鯜愺嘌嵶茲鲙恿", 2_871_857_216 },
            { "129 chars of ASCII", 129, "2ktT6LUYyk4Pjxtl", "KhXX7dWkLLbscycq", 3_579_093_419 },
            { "85 chars of 3 bytes", 255, "鑿巍宩坻郑赌粝险暘篖簬酯鳣顧幾庒", "籸虚幝墽烠筃達塬怶癎屣觕戇澁駲痁", 1_718_291_236 },
            { "256 chars of ASCII", 256, "2PVI8NBUvndIwr2E", "xc9BQ4uLpIWZPOrf", 1_342_101_721 },
            { "86 chars of 3 bytes", 258, "钁式蜆凁橼阦蔰鵸忠懗剂窣撿靬嶛鳼", "謀嵽岉觢棔內戢嬊储白彥苜鉔闎餵鷰", 3_929_384_260 },
            { "256 chars of 3 bytes", 768, "鑐蓝毈绲猱碰楰野堔纜笛邀霖拓鈯蝙", "觲懬摫餥犹雘溒綃惠詳逾讘翻鎒秱蕈", 1_747_467_883 },
            { "341 chars of 3 bytes", 1023, "鑬鬶韊孳驒蔝瞓嫼姦膍鯏皶鄚賡谎蠜", "遢镱琬澮鬑乁爘簆藡鱠鈴艓皨敍恩剖", 3_107_334_649 },
            { "1,024 chars of ASCII", 1024, "2N45gJLJhyrBp817", "Hbj5x3ToJcKiBM31", 2_674_459_570 },
            { "1,025 chars of ASCII", 1025, "2lXOESLWeGC6Jyu3", "Lh671y3jGlhTjbgk", 4_195_308_204 },
            { "342 chars of 3 bytes", 1026, "鑶鄷攴臚鷑靆畖鱯陚遘閖箮俚卢憸堙", "俤睘柗踀莠鐝迲璷鮕牣邔筣銰瘌郞塎", 453_185_302 },
        };

    [Fact]
    public void HasTheShapesInTheirOrder() =>
        Assert.Equal(TypeScriptShapes.Select(row => (string)row.Data.Item1), StringShapes.All.Select(shape => shape.Name));

    [Theory]
    [MemberData(nameof(TypeScriptShapes))]
    public void GeneratesTheTypeScriptStrings(string name, int utf8Length, string first, string last, uint hash)
    {
        var strings = StringShapes.All.Single(shape => shape.Name == name).Strings;

        Assert.Equal(StringShapes.Count, strings.Length);
        Assert.All(strings, value => Assert.Equal(utf8Length, Encoding.UTF8.GetByteCount(value)));
        Assert.Equal(first, Start(strings[0]));
        Assert.Equal(last, Start(strings[^1]));
        Assert.Equal(hash, Hash(strings));
    }

    [Fact]
    public void EveryCodecReadsBackEveryShape()
    {
        foreach (var shape in StringShapes.All)
        {
            foreach (var codec in StringTables.Codecs)
            {
                Assert.Equal(shape.Strings, codec.DeserializeStrings(codec.SerializeStrings(shape.Strings)));
            }
        }
    }

    /// <summary>tafla-gen writes the tables that TableBuilder writes of the same strings</summary>
    [Fact]
    public void TaflaGenWritesTheBuildersBytes()
    {
        foreach (var shape in StringShapes.All)
        {
            Assert.Equal(default(TaflaCodec).SerializeStrings(shape.Strings), default(TaflaGenCodec).SerializeStrings(shape.Strings));
        }
    }

    /// <summary>tafla-gen lends the bytes of each shape from the thread's scratch, as it writes them into new bytes</summary>
    [Fact]
    public void TaflaGenLendsTheBytesThatItWritesIntoNewBytes()
    {
        foreach (var shape in StringShapes.All)
        {
            var expected = default(TaflaGenCodec).SerializeStrings(shape.Strings);
            Assert.Equal(expected, default(TaflaGenCodec).SerializeStringsBorrowed(shape.Strings).ToArray());

            var bufferWriter = new ArrayBufferWriter<byte>();
            Assert.Equal(expected.Length, default(TaflaGenCodec).SerializeStringsTo(shape.Strings, bufferWriter));
            Assert.Equal(expected, bufferWriter.WrittenSpan.ToArray());
        }
    }

    /// <summary>
    /// tafla-gen encodes the 16 strings once, into the thread's scratch, and copies them into the table
    /// at once, and counts strings that may take more room than a scratch has. Strings of different
    /// lengths, empty ones, lone surrogates and characters outside the Basic Multilingual Plane among
    /// them, with one as long as a scratch has room for, or <paramref name="longer"/>, are the
    /// builder's bytes
    /// </summary>
    [Theory]
    [InlineData(-21_000)]
    [InlineData(-2)]
    [InlineData(-1)]
    [InlineData(0)]
    [InlineData(1)]
    [InlineData(2)]
    [InlineData(50_000)]
    public void TaflaGenWritesTheBuildersBytesOfStringsWithAnyRoom(int longer)
    {
        var strings = new string[StringShapes.Count];
        for (var index = 0; index < strings.Length; index++)
        {
            strings[index] = (index % 4) switch
            {
                0 => "",
                1 => new string('a', index) + "\ud83e\udd80",
                2 => "\udc00" + new string('é', index) + "\ud800",
                _ => new string('€', index),
            };
        }

        // The longest that fills a scratch with the others: each string has a count of 4 bytes there
        strings[5] = "";
        var others = strings.Sum(value => StringScratch.Room(value, OffsetType.UInt32));
        var longest = (int)(StringScratch.MaxRoom - others) / 3;
        Assert.Equal(StringScratch.MaxRoom, others + 3 * longest);

        strings[5] = new string('€', longest + longer);
        var written = default(TaflaGenCodec).SerializeStrings(strings);

        Assert.Equal(default(TaflaCodec).SerializeStrings(strings), written);
        Assert.Equal(written, default(TaflaGenCodec).SerializeStringsBorrowed(strings).ToArray());
        Assert.Equal(strings[5], default(TaflaGenCodec).DeserializeStrings(written)[5]);
    }

    /// <summary>The first 16 UTF-16 code units of a string, or all of a shorter one</summary>
    private static string Start(string value) => value.Length > 16 ? value[..16] : value;

    /// <summary>Hashes every string's UTF-16 code units, as the TypeScript script that printed the hashes did with 32-bit integers</summary>
    private static uint Hash(string[] strings)
    {
        var hash = 0u;
        foreach (var value in strings)
        {
            foreach (var character in value)
            {
                hash = unchecked(hash * 31 + character);
            }
        }

        return hash;
    }
}
