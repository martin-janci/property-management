/**
 * FaultForm component tests (Epic 126, Story 126.3).
 * Tests for AI suggestion feedback loop.
 */

/// <reference types="vitest/globals" />
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { FaultForm, type FaultFormData } from './FaultForm';

// Mock URL APIs for PhotoUploader
URL.createObjectURL = vi.fn(() => 'blob:mock-url');
URL.revokeObjectURL = vi.fn();

// Mock translations
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) => {
      const translations: Record<string, string> = {
        'faults.photo.sectionTitle': 'Add Photos',
        'faults.photo.sectionDescription': 'Start by uploading photos',
        'faults.photo.addPhotos': 'Add Photos',
        'faults.photo.dragOrClick': 'Drag or click',
        'faults.photo.maxPhotos': `${params?.max} more`,
        'faults.photo.selectPhotos': 'Select photos',
        'faults.photo.dropZoneLabel': 'Drop zone',
        'faults.photo.acceptedFormats': 'JPEG, PNG',
        'faults.photo.maxSize': 'Max 10MB',
        'faults.ai.suggestion': 'AI Suggestion',
        'faults.ai.accepted': 'Accepted',
        'faults.ai.suggestionRegion': 'AI suggestion',
        'faults.ai.confidenceLabel': 'Confidence',
        'faults.ai.confidenceProgress': 'Progress',
        'faults.ai.confidence.high': 'High',
        'faults.ai.confidence.medium': 'Medium',
        'faults.ai.confidence.low': 'Low',
        'faults.ai.acceptSuggestion': 'Accept Suggestion',
        'faults.ai.modifySuggestion': 'Modify',
        'faults.ai.lowConfidenceNote': 'Low confidence note',
        'faults.form.building': 'Building',
        'faults.form.selectBuilding': 'Select building',
        'faults.form.unit': 'Unit',
        'faults.form.title': 'Title',
        'faults.form.titlePlaceholder': 'Title placeholder',
        'faults.form.descriptionPlaceholder': 'Description',
        'faults.form.locationPlaceholder': 'Location',
        'faults.form.category': 'Category',
        'faults.form.commonAreaNotApplicable': 'Common area',
        'faults.form.notSpecified': 'Not specified',
        'faults.form.submitting': 'Submitting',
        'faults.form.submitFault': 'Submit',
        'faults.form.errors.buildingRequired': 'Building required',
        'faults.form.errors.titleRequired': 'Title required',
        'faults.form.errors.descriptionRequired': 'Description required',
        'faults.description': 'Description',
        'faults.location': 'Location',
        'faults.priority': 'Priority',
        'faults.categoryPlumbing': 'Plumbing',
        'faults.categoryElectrical': 'Electrical',
        'faults.categoryHeating': 'Heating',
        'faults.categoryStructural': 'Structural',
        'faults.categoryExterior': 'Exterior',
        'faults.categoryElevator': 'Elevator',
        'faults.categoryCommonArea': 'Common Area',
        'faults.categorySecurity': 'Security',
        'faults.categoryCleaning': 'Cleaning',
        'faults.categoryOther': 'Other',
        'faults.priorityLow': 'Low',
        'faults.priorityMedium': 'Medium',
        'faults.priorityHigh': 'High',
        'faults.priorityUrgent': 'Urgent',
        'faults.category.plumbing': 'Plumbing',
        'faults.category.other': 'Other',
        'common.cancel': 'Cancel',
        'common.optional': 'optional',
        'common.expand': 'Expand',
        'common.collapse': 'Collapse',
      };
      return translations[key] || key;
    },
  }),
}));

describe('FaultForm', () => {
  const mockBuildings = [
    { id: 'b1', name: 'Building 1' },
    { id: 'b2', name: 'Building 2' },
  ];
  const mockUnits = [{ id: 'u1', designation: 'Unit 1' }];
  const mockOnSubmit = vi.fn();
  const mockOnCancel = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders form fields', () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
      />
    );

    expect(screen.getByLabelText(/building/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/title/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/description/i)).toBeInTheDocument();
  });

  it('shows photo uploader when enablePhotoFirst is true', () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
        enablePhotoFirst
      />
    );

    // Photo section title should be visible
    expect(screen.getByRole('heading', { name: 'Add Photos' })).toBeInTheDocument();
  });

  function addPhoto() {
    const file = new File(['img'], 'leak.jpg', { type: 'image/jpeg' });
    fireEvent.change(screen.getByLabelText('Select photos'), { target: { files: [file] } });
  }

  it('shows AI suggestion badge only once a photo is added', () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
        enablePhotoFirst
        aiSuggestion={{ category: 'plumbing', confidence: 0.85, priority: 'medium' }}
      />
    );

    // The suggestion is shown only when photos.length > 0.
    expect(screen.queryByRole('region', { name: 'AI suggestion' })).not.toBeInTheDocument();

    addPhoto();

    const badge = screen.getByRole('region', { name: 'AI suggestion' });
    expect(badge).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Accept Suggestion' })).toBeInTheDocument();
  });

  it('includes accepted AI feedback when the suggestion was accepted and form is submitted', async () => {
    const suggestion = {
      category: 'plumbing' as const,
      confidence: 0.85,
      priority: 'medium' as const,
    };
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
        enablePhotoFirst
        aiSuggestion={suggestion}
      />
    );

    addPhoto();
    fireEvent.click(screen.getByRole('button', { name: 'Accept Suggestion' }));

    // Fill required fields
    fireEvent.change(screen.getByLabelText(/building/i), { target: { value: 'b1' } });
    fireEvent.change(screen.getByLabelText(/title/i), { target: { value: 'Test Title' } });
    fireEvent.change(screen.getByLabelText(/description/i), {
      target: { value: 'Test Description' },
    });

    fireEvent.click(screen.getByText('Submit'));

    await waitFor(() => expect(mockOnSubmit).toHaveBeenCalledTimes(1));
    const submittedData: FaultFormData = mockOnSubmit.mock.calls[0][0];
    expect(submittedData.buildingId).toBe('b1');
    expect(submittedData.title).toBe('Test Title');
    expect(submittedData.category).toBe('plumbing');
    expect(submittedData.priority).toBe('medium');
    expect(submittedData.aiSuggestionFeedback).toEqual({
      suggestion,
      accepted: true,
      finalCategory: 'plumbing',
      finalPriority: 'medium',
    });
  });

  it('reports a not-accepted AI suggestion in the submitted feedback', async () => {
    const suggestion = {
      category: 'plumbing' as const,
      confidence: 0.85,
      priority: 'medium' as const,
    };
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
        enablePhotoFirst
        aiSuggestion={suggestion}
      />
    );

    fireEvent.change(screen.getByLabelText(/building/i), { target: { value: 'b1' } });
    fireEvent.change(screen.getByLabelText(/title/i), { target: { value: 'Test Title' } });
    fireEvent.change(screen.getByLabelText(/description/i), {
      target: { value: 'Test Description' },
    });
    fireEvent.click(screen.getByText('Submit'));

    await waitFor(() => expect(mockOnSubmit).toHaveBeenCalledTimes(1));
    const submittedData: FaultFormData = mockOnSubmit.mock.calls[0][0];
    expect(submittedData.aiSuggestionFeedback).toEqual({
      suggestion,
      accepted: false,
      finalCategory: 'other',
      finalPriority: undefined,
    });
  });

  it('shows required errors (not a crash) when title/description are typed then cleared', async () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
      />
    );

    fireEvent.change(screen.getByLabelText(/building/i), { target: { value: 'b1' } });
    const title = screen.getByLabelText(/title/i);
    const description = screen.getByLabelText(/description/i);
    fireEvent.change(title, { target: { value: 'Leak' } });
    fireEvent.change(description, { target: { value: 'Water' } });
    fireEvent.change(title, { target: { value: '' } });
    fireEvent.change(description, { target: { value: '' } });

    expect(() => fireEvent.click(screen.getByText('Submit'))).not.toThrow();

    await waitFor(() => {
      expect(screen.getByText('Title required')).toBeInTheDocument();
      expect(screen.getByText('Description required')).toBeInTheDocument();
    });
    expect(mockOnSubmit).not.toHaveBeenCalled();
  });

  it('validates required fields', async () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
      />
    );

    // Submit without filling required fields
    fireEvent.click(screen.getByText('Submit'));

    await waitFor(() => {
      expect(screen.getByText('Building required')).toBeInTheDocument();
      expect(screen.getByText('Title required')).toBeInTheDocument();
      expect(screen.getByText('Description required')).toBeInTheDocument();
    });

    expect(mockOnSubmit).not.toHaveBeenCalled();
  });

  it('calls onCancel when cancel button is clicked', () => {
    render(
      <FaultForm
        buildings={mockBuildings}
        units={mockUnits}
        onSubmit={mockOnSubmit}
        onCancel={mockOnCancel}
      />
    );

    fireEvent.click(screen.getByText('Cancel'));

    expect(mockOnCancel).toHaveBeenCalled();
  });
});
