package main

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
)

// Reads a complete stream from the loopback fixture. The receiver checks the
// header and sequence, skips payload bytes, and acknowledges complete frames
// in batches. Only an incomplete header is copied across reads.
func receiveBatches(reader io.Reader, writer io.Writer) error {
	buffer := make([]byte, 512*1024)
	var replies [1024]byte
	var sequence uint64
	carried := 0
	remaining := 0
	for {
		read, readErr := reader.Read(buffer[carried:])
		data := buffer[:carried+read]
		acknowledgements := replies[:0]
		for len(data) > 0 {
			if remaining == 0 {
				header, payload, err := fixturePublish(data, packetID(sequence))
				if err != nil {
					return err
				}
				if header == 0 {
					break
				}
				data = data[header:]
				remaining = payload
			}
			consumed := min(remaining, len(data))
			data = data[consumed:]
			remaining -= consumed
			if remaining == 0 {
				id := packetID(sequence)
				acknowledgements = append(acknowledgements, 0x40, 2, byte(id>>8), byte(id))
				sequence++
				if len(acknowledgements) == len(replies) {
					if err := writeReplies(writer, acknowledgements); err != nil {
						return err
					}
					acknowledgements = replies[:0]
				}
			}
		}
		if err := writeReplies(writer, acknowledgements); err != nil {
			return err
		}
		carried = copy(buffer, data)
		if readErr != nil {
			if readErr != io.EOF {
				return readErr
			}
			if carried != 0 || remaining != 0 {
				return io.ErrUnexpectedEOF
			}
			return nil
		}
	}
}

func writeReplies(writer io.Writer, replies []byte) error {
	if len(replies) == 0 {
		return nil
	}
	written, err := writer.Write(replies)
	if err == nil && written != len(replies) {
		return io.ErrShortWrite
	}
	return err
}

// A zero header length means the next read must provide the rest of the header.
func fixturePublish(data []byte, expectedID uint16) (header, payload int, err error) {
	if len(data) < 5 {
		return 0, 0, nil
	}
	length, encoded, err := variableInt(data[1:5])
	if err != nil || data[0] != 0x32 || length < 5 || length > 2*1024*1024+64 {
		return 0, 0, errors.New("invalid PUBLISH in reference receiver")
	}
	body := data[1+encoded:]
	if len(body) < 2 {
		return 0, 0, nil
	}
	topicBytes := int(binary.BigEndian.Uint16(body))
	if topicBytes == 0 || topicBytes > 64 || topicBytes+5 >= length {
		return 0, 0, errors.New("invalid topic length")
	}
	prefixBytes := topicBytes + 5
	if len(body) < prefixBytes {
		return 0, 0, nil
	}
	if !bytes.HasPrefix(body[2:2+topicBytes], []byte("capacity/live/device-")) {
		return 0, 0, errors.New("unexpected topic prefix")
	}
	id := body[2+topicBytes : prefixBytes]
	if id[2] != 0 || binary.BigEndian.Uint16(id[:2]) != expectedID {
		return 0, 0, errors.New("unexpected PUBLISH sequence or properties")
	}
	return 1 + encoded + prefixBytes, length - prefixBytes, nil
}
