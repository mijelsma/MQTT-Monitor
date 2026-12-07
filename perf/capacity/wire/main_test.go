package main

import (
	"bufio"
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"testing"
)

func TestPublishFrameSizes(t *testing.T) {
	for _, size := range []int{256, 32768, 1048576} {
		header := publishHeader(42, size)
		binary.BigEndian.PutUint16(header[len(header)-3:], packetID(65535))
		payload := jsonPayload(size)
		stream := bufio.NewReader(bytes.NewReader(append(header, payload...)))

		packetType, remaining, err := packetHeader(stream)
		if err != nil || packetType != 0x32 || remaining != len(header)+size-(1+len(binary.AppendUvarint(nil, uint64(remaining)))) {
			t.Fatalf("wire header for %d bytes: type %x, length %d, error %v",
				size, packetType, remaining, err)
		}
		if len(payload) != size || !json.Valid(payload) {
			t.Fatalf("invalid JSON payload of size %d", size)
		}
		idOffset := len(header) - 3
		if binary.BigEndian.Uint16(header[idOffset:]) != 1 || header[idOffset+2] != 0 {
			t.Fatal("expected packet ID to wrap to 1 with an empty property block")
		}
	}
}

func TestReceiveMaximum(t *testing.T) {
	limit, err := receiveMaximum([]byte{3, 0x21, 0x00, 0x14})
	if err != nil || limit != 20 {
		t.Fatalf("expected a twenty-packet receive window, got %d (%v)", limit, err)
	}
	if _, err := receiveMaximum([]byte{3, 0x21, 0x00, 0x00}); err == nil {
		t.Fatal("zero receive window was accepted")
	}
}

func TestBatchedReceiverAcknowledgesCompleteFragmentedFrames(t *testing.T) {
	var readers []io.Reader
	for index, size := range []int{256, 32768, 1048576} {
		header := publishHeader(index, size)
		binary.BigEndian.PutUint16(header[len(header)-3:], packetID(uint64(index)))
		frame := append(header, jsonPayload(size)...)
		readers = append(readers, bytes.NewReader(frame[:3]), bytes.NewReader(frame[3:31]), bytes.NewReader(frame[31:]))
	}
	var replies bytes.Buffer
	if err := receiveBatches(io.MultiReader(readers...), &replies); err != nil {
		t.Fatal(err)
	}
	want := []byte{0x40, 2, 0, 1, 0x40, 2, 0, 2, 0x40, 2, 0, 3}
	if !bytes.Equal(replies.Bytes(), want) {
		t.Fatalf("got PUBACKs %x, want %x", replies.Bytes(), want)
	}
}

func TestBatchedReceiverRejectsShortOrOutOfOrderFrames(t *testing.T) {
	header := publishHeader(0, 256)
	binary.BigEndian.PutUint16(header[len(header)-3:], 1)
	var replies bytes.Buffer
	if err := receiveBatches(bytes.NewReader(header), &replies); !errors.Is(err, io.ErrUnexpectedEOF) {
		t.Fatalf("expected truncated frame error, got %v", err)
	}
	binary.BigEndian.PutUint16(header[len(header)-3:], 2)
	if err := receiveBatches(bytes.NewReader(append(header, jsonPayload(256)...)), &replies); err == nil {
		t.Fatal("expected a sequence error")
	}
	if replies.Len() != 0 {
		t.Fatal("an incomplete or invalid frame was acknowledged")
	}
}
