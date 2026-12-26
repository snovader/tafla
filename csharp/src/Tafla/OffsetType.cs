using System;
using System.Diagnostics.CodeAnalysis;
using System.Globalization;

namespace Tafla;

/// <summary>
/// A table's offset type: the unsigned integer type of its header slots, field offsets, counts,
/// lengths and item ends, which limits how long the table can be. Each value is named after its
/// type, as SPEC.md and schemas name it, and its offset size is its width in bytes.
/// </summary>
/// <remarks>
/// <see cref="UInt32"/> is 0, the default value, so that the default <see cref="TableLayout"/> has
/// the default offset type.
/// </remarks>
[SuppressMessage(
    "Naming",
    "CA1720:Identifier contains type name",
    Justification = "Each offset type is named after the unsigned integer type that it is"
)]
public enum OffsetType : byte
{
    /// <summary><c>uint32</c>, for tables of up to 4 GiB, or as long as a .NET array can be. The default.</summary>
    UInt32 = 0,

    /// <summary><c>uint16</c>, for tables of up to 65,535 bytes.</summary>
    UInt16 = 1,

    /// <summary><c>uint8</c>, for tables of up to 255 bytes.</summary>
    UInt8 = 2,
}

/// <summary>The offset size and the largest value of an <see cref="OffsetType"/>.</summary>
public static class OffsetTypeExtensions
{
    extension(OffsetType offsetType)
    {
        /// <summary>The offset size, the type's width in bytes: 1, 2 or 4.</summary>
        public int Size => 4 >> (int)offsetType;

        /// <summary>The type's largest value, which is also the longest table that its offsets address.</summary>
        public uint MaxValue => uint.MaxValue >> (32 - 8 * offsetType.Size);

        /// <summary>The type's name as SPEC.md spells it: <c>uint8</c>, <c>uint16</c> or <c>uint32</c>.</summary>
        public string Name =>
            offsetType switch
            {
                OffsetType.UInt8 => "uint8",
                OffsetType.UInt16 => "uint16",
                OffsetType.UInt32 => "uint32",
                // The number that Enum.ToString() returns, without calling it: the errors' messages use
                // the name, so a call would link .NET's formatting of enums and the reflection behind
                // it, about 70 KB, into an app compiled ahead of time that doesn't otherwise use them
                _ => ((byte)offsetType).ToString(CultureInfo.InvariantCulture),
            };

        /// <summary>
        /// The name of the enum's member, or another value's number, as <see cref="Enum.ToString()"/>
        /// returns it, for a <see cref="TableLayout"/> to print without calling that
        /// </summary>
        internal string MemberName =>
            offsetType switch
            {
                OffsetType.UInt8 => nameof(OffsetType.UInt8),
                OffsetType.UInt16 => nameof(OffsetType.UInt16),
                OffsetType.UInt32 => nameof(OffsetType.UInt32),
                _ => offsetType.Name,
            };
    }

    /// <summary>Whether the value is one of the offset types, rather than another byte.</summary>
    internal static bool IsDefined(OffsetType offsetType) => offsetType <= OffsetType.UInt8;

    /// <summary>
    /// Throws the error of an argument that isn't one of the offset types. It holds the byte, since its
    /// message would format the enum with <see cref="Enum.ToString()"/>, which <c>Name</c> avoids.
    /// </summary>
    [DoesNotReturn]
    internal static void ThrowNotDefined(OffsetType offsetType, string parameter) =>
        throw new ArgumentOutOfRangeException(parameter, (byte)offsetType, "Not an offset type");
}
